use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diag::Diagnostic;

/// Static checker pass for `@realtime` functions and methods.
///
/// Diagnostic codes:
/// - `E5001`: heap allocation inside `@realtime` (`f"..."`, `String.from`/`try_from`, `Vec.new`, `push*`)
/// - `E5002`: implicit heap deallocation/drop inside `@realtime` (owned `String`/`Vec`/destructor structs
///            as local bindings, reassignments, or by-value parameters; `brw`/`mut` borrows are allowed)
/// - `E5003`: calling a non-`@realtime` function/method or blocking builtin (`print`/`println`)
///
/// `@raw` blocks inside `@realtime` are intentionally unchecked (matching the `@realtime @raw` escape hatch).
pub struct RealtimeChecker<'a> {
    file: &'a str,
    rt_fns: HashSet<String>,
    rt_any_methods: HashSet<String>,
    structs: HashMap<String, StructDecl>,
    heap_structs: HashSet<String>,
    /// Variable name -> is_heap_owning in current `@realtime` function scopes
    scopes: Vec<HashMap<String, bool>>,
}

impl<'a> RealtimeChecker<'a> {
    pub fn new(file: &'a str) -> Self {
        Self {
            file,
            rt_fns: HashSet::new(),
            rt_any_methods: HashSet::new(),
            structs: HashMap::new(),
            heap_structs: HashSet::new(),
            scopes: Vec::new(),
        }
    }

    /// Register exported `@realtime` functions from imported modules so cross-module calls work.
    pub fn set_imported_realtime(&mut self, names: HashSet<String>) {
        for n in names {
            self.rt_fns.insert(n);
        }
    }

    pub fn set_imported_realtime_methods(&mut self, names: HashSet<String>) {
        for n in names {
            self.rt_any_methods.insert(n);
        }
    }

    fn err(&self, span: Span, code: &'static str, msg: impl Into<String>) -> Diagnostic {
        Diagnostic::new(self.file, span.line, span.col, code, msg)
    }

    pub fn check_program(&mut self, prog: &Program) -> Result<(), Diagnostic> {
        self.collect_items(&prog.items);
        self.compute_heap_structs();

        for item in &prog.items {
            self.check_item(item)?;
        }
        Ok(())
    }

    fn collect_items(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::Struct(s) => {
                    self.structs.insert(s.name.clone(), s.clone());
                }
                Item::Fn(f) => {
                    if f.is_realtime {
                        self.rt_fns.insert(f.name.clone());
                    }
                }
                Item::ExternFn(ef) => {
                    if ef.is_realtime {
                        self.rt_fns.insert(ef.name.clone());
                    }
                }
                Item::Impl(imp) => {
                    for m in &imp.methods {
                        if m.is_realtime {
                            self.rt_any_methods.insert(m.name.clone());
                        }
                    }
                }
                Item::Cfg { item: inner, .. } => {
                    self.collect_items(std::slice::from_ref(inner.as_ref()));
                }
                _ => {}
            }
        }
    }

    fn compute_heap_structs(&mut self) {
        let mut changed = true;
        while changed {
            changed = false;
            let names: Vec<String> = self.structs.keys().cloned().collect();
            for name in names {
                if self.heap_structs.contains(&name) {
                    continue;
                }
                let s = self.structs.get(&name).unwrap();
                let is_heap = s.destroy.is_some()
                    || s.super_name
                        .as_ref()
                        .map(|sup| self.heap_structs.contains(sup))
                        .unwrap_or(false)
                    || s.fields.iter().any(|f| self.type_owns_heap(&f.ty));
                if is_heap {
                    self.heap_structs.insert(name);
                    changed = true;
                }
            }
        }
    }

    fn type_owns_heap(&self, tr: &TypeRef) -> bool {
        match &tr.kind {
            TypeKind::Named { name, args } => {
                if name == "String" || name == "Vec" || name == "Box" || name == "HashMap" {
                    return true;
                }
                if self.heap_structs.contains(name) {
                    return true;
                }
                args.iter().any(|a| self.type_owns_heap(a))
            }
            TypeKind::Array { elem, .. } => self.type_owns_heap(elem),
            TypeKind::Tuple(elems) => elems.iter().any(|e| self.type_owns_heap(e)),
        }
    }

    fn is_heap_expr(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::FStr(_) => true,
            ExprKind::Ident(n) => self.lookup_is_heap(n),
            ExprKind::Unary { expr: inner, .. } => self.is_heap_expr(inner),
            ExprKind::ObjLit { name, .. } => self.heap_structs.contains(name),
            ExprKind::Call { callee, .. } => {
                if let ExprKind::Field { base, field } = &callee.kind {
                    if let ExprKind::Ident(ty_name) = &base.kind {
                        if ty_name == "String" && (field == "from" || field == "try_from") {
                            return true;
                        }
                        if (ty_name == "Vec" || ty_name == "Box" || ty_name == "HashMap") && field == "new" {
                            return true;
                        }
                    }
                }
                false
            }
            _ => false,
        }
    }

    fn lookup_is_heap(&self, name: &str) -> bool {
        for scope in self.scopes.iter().rev() {
            if let Some(&v) = scope.get(name) {
                return v;
            }
        }
        false
    }

    fn check_item(&mut self, item: &Item) -> Result<(), Diagnostic> {
        match item {
            Item::Fn(f) if f.is_realtime => self.check_rt_fn(f),
            Item::Impl(imp) => {
                for m in &imp.methods {
                    if m.is_realtime {
                        self.check_rt_fn(m)?;
                    }
                }
                Ok(())
            }
            Item::Cfg { item: inner, .. } => self.check_item(inner),
            _ => Ok(()),
        }
    }

    fn check_rt_fn(&mut self, f: &FnDecl) -> Result<(), Diagnostic> {
        self.scopes.clear();
        self.scopes.push(HashMap::new());

        for p in &f.params {
            let owns_heap = p
                .ty
                .as_ref()
                .map(|t| self.type_owns_heap(t))
                .unwrap_or(false);
            if p.kind == ParamKind::Value && owns_heap {
                return Err(self.err(
                    p.span,
                    "E5002",
                    format!(
                        "@realtime parameter '{}' owns a heap type and would be dropped on return; use 'brw' or 'mut'",
                        p.name
                    ),
                ));
            }
            self.scopes
                .last_mut()
                .unwrap()
                .insert(p.name.clone(), p.kind == ParamKind::Value && owns_heap);
        }

        self.check_block(&f.body)?;
        self.scopes.clear();
        Ok(())
    }

    fn check_block(&mut self, block: &Block) -> Result<(), Diagnostic> {
        self.scopes.push(HashMap::new());
        for s in &block.stmts {
            self.check_stmt(s)?;
        }
        self.scopes.pop();
        Ok(())
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Result<(), Diagnostic> {
        match stmt {
            // @realtime @raw escape hatch: do NOT inspect raw bodies.
            Stmt::Raw(_) => Ok(()),
            Stmt::Block(b) => self.check_block(b),
            Stmt::Let {
                name,
                ty,
                init,
                span,
                ..
            } => {
                self.check_expr(init)?;
                let owns_heap = ty
                    .as_ref()
                    .map(|t| self.type_owns_heap(t))
                    .unwrap_or_else(|| self.is_heap_expr(init));
                if owns_heap && name != "_" {
                    return Err(self.err(
                        *span,
                        "E5002",
                        format!(
                            "local binding '{}' owns a heap type inside @realtime and would be implicitly freed at scope exit",
                            name
                        ),
                    ));
                }
                if name != "_" {
                    self.scopes
                        .last_mut()
                        .unwrap()
                        .insert(name.clone(), owns_heap);
                }
                Ok(())
            }
            Stmt::LetElseErr {
                name,
                ty,
                value,
                err_name,
                body,
                span,
                ..
            } => {
                self.check_expr(value)?;
                self.scopes.push(HashMap::new());
                if err_name != "_" {
                    self.scopes.last_mut().unwrap().insert(err_name.clone(), false);
                }
                for s in &body.stmts {
                    self.check_stmt(s)?;
                }
                self.scopes.pop();
                let owns_heap = ty
                    .as_ref()
                    .map(|t| self.type_owns_heap(t))
                    .unwrap_or_else(|| self.is_heap_expr(value));
                if owns_heap && name != "_" {
                    return Err(self.err(
                        *span,
                        "E5002",
                        format!(
                            "local binding '{}' owns a heap type inside @realtime and would be implicitly freed at scope exit",
                            name
                        ),
                    ));
                }
                if name != "_" {
                    self.scopes
                        .last_mut()
                        .unwrap()
                        .insert(name.clone(), owns_heap);
                }
                Ok(())
            }
            Stmt::LetTuple {
                names, init, span, ..
            } => {
                self.check_expr(init)?;
                let owns_heap = self.is_heap_expr(init);
                for n in names {
                    if n != "_" {
                        if owns_heap {
                            return Err(self.err(
                                *span,
                                "E5002",
                                format!(
                                    "local binding '{}' owns a heap type inside @realtime and would be implicitly freed at scope exit",
                                    n
                                ),
                            ));
                        }
                        self.scopes.last_mut().unwrap().insert(n.clone(), owns_heap);
                    }
                }
                Ok(())
            }
            Stmt::LetOrElse {
                name,
                ty,
                value,
                diverge,
                span,
                ..
            } => {
                self.check_expr(value)?;
                self.check_stmt(diverge)?;
                let owns_heap = ty
                    .as_ref()
                    .map(|t| self.type_owns_heap(t))
                    .unwrap_or_else(|| self.is_heap_expr(value));
                if owns_heap && name != "_" {
                    return Err(self.err(
                        *span,
                        "E5002",
                        format!(
                            "local binding '{}' owns a heap type inside @realtime and would be implicitly freed at scope exit",
                            name
                        ),
                    ));
                }
                if name != "_" {
                    self.scopes
                        .last_mut()
                        .unwrap()
                        .insert(name.clone(), owns_heap);
                }
                Ok(())
            }
            Stmt::Borrow { name, init, .. } => {
                self.check_expr(init)?;
                if name != "_" {
                    self.scopes.last_mut().unwrap().insert(name.clone(), false);
                }
                Ok(())
            }
            Stmt::Assign {
                target,
                value,
                span,
            } => {
                if let ExprKind::Ident(n) = &target.kind {
                    if self.lookup_is_heap(n) {
                        return Err(self.err(
                            *span,
                            "E5002",
                            format!(
                                "reassigning heap-owning '{}' inside @realtime would implicitly free the previous value",
                                n
                            ),
                        ));
                    }
                }
                self.check_expr(target)?;
                self.check_expr(value)
            }
            Stmt::Expr(e) => self.check_expr(e),
            Stmt::Return { value, .. } => {
                if let Some(v) = value {
                    self.check_expr(v)?;
                }
                Ok(())
            }
            Stmt::Break(_) | Stmt::Continue(_) => Ok(()),
            Stmt::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                self.check_expr(cond)?;
                self.check_block(then_block)?;
                if let Some(eb) = else_block {
                    self.check_block(eb)?;
                }
                Ok(())
            }
            Stmt::IfLet { value, body, .. } => {
                self.check_expr(value)?;
                self.check_block(body)
            }
            Stmt::While { cond, body, .. } => {
                self.check_expr(cond)?;
                self.check_block(body)
            }
            Stmt::For {
                start, end, body, ..
            } => {
                self.check_expr(start)?;
                self.check_expr(end)?;
                self.check_block(body)
            }
            Stmt::ForEach { iter, body, .. } => {
                self.check_expr(iter)?;
                self.check_block(body)
            }
            Stmt::Defer { body, .. } => self.check_block(body),
            Stmt::Match { value, arms, .. } => {
                self.check_expr(value)?;
                for arm in arms {
                    self.check_block(&arm.body)?;
                }
                Ok(())
            }
        }
    }

    fn check_expr(&mut self, expr: &Expr) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::RawExpr(_) => Ok(()),
            ExprKind::FStr(_) => Err(self.err(
                expr.span,
                "E5001",
                "interpolated f\"...\" string allocates on the heap and is forbidden inside @realtime",
            )),
            ExprKind::Call { callee, args, .. } => {
                for a in args {
                    self.check_expr(a)?;
                }
                self.check_call_target(callee, expr.span)
            }
            ExprKind::SuperCall { method, args } => {
                for a in args {
                    self.check_expr(a)?;
                }
                if !self.rt_any_methods.contains(method) {
                    return Err(self.err(
                        expr.span,
                        "E5003",
                        format!(
                            "call to non-@realtime method 'super.{}' inside @realtime",
                            method
                        ),
                    ));
                }
                Ok(())
            }
            ExprKind::Unary { expr: inner, .. }
            | ExprKind::Cast { expr: inner, .. } => self.check_expr(inner),
            ExprKind::Binary { lhs, rhs, .. }
            | ExprKind::OrElse { lhs, rhs } => {
                self.check_expr(lhs)?;
                self.check_expr(rhs)
            }
            ExprKind::InRange { value, start, end } => {
                self.check_expr(value)?;
                self.check_expr(start)?;
                self.check_expr(end)
            }
            ExprKind::Index { base, index } => {
                self.check_expr(base)?;
                self.check_expr(index)
            }
            ExprKind::Field { base, .. } => self.check_expr(base),
            ExprKind::ObjLit { name, fields, .. } => {
                if self.heap_structs.contains(name) {
                    return Err(self.err(
                        expr.span,
                        "E5002",
                        format!(
                            "constructing heap-owning struct '{}' inside @realtime may allocate or implicitly free",
                            name
                        ),
                    ));
                }
                for f in fields {
                    self.check_expr(&f.value)?;
                }
                Ok(())
            }
            ExprKind::ArrayLit(elems) | ExprKind::Tuple(elems) => {
                for el in elems {
                    self.check_expr(el)?;
                }
                Ok(())
            }
            ExprKind::Lambda {
                params,
                expr_body,
                block_body,
                ..
            } => {
                self.scopes.push(HashMap::new());
                for p in params {
                    let owns = p
                        .ty
                        .as_ref()
                        .map(|t| self.type_owns_heap(t))
                        .unwrap_or(false);
                    if p.kind == ParamKind::Value && owns {
                        return Err(self.err(
                            p.span,
                            "E5002",
                            format!(
                                "@realtime lambda parameter '{}' owns a heap type; use 'brw' or 'mut'",
                                p.name
                            ),
                        ));
                    }
                    self.scopes.last_mut().unwrap().insert(p.name.clone(), false);
                }
                if let Some(e) = expr_body {
                    self.check_expr(e)?;
                }
                if let Some(b) = block_body {
                    for s in &b.stmts {
                        self.check_stmt(s)?;
                    }
                }
                self.scopes.pop();
                Ok(())
            }
            ExprKind::Match { value, arms } => {
                self.check_expr(value)?;
                for arm in arms {
                    self.check_expr(&arm.value)?;
                }
                Ok(())
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Bool(_)
            | ExprKind::Char(_)
            | ExprKind::Str(_)
            | ExprKind::Nil
            | ExprKind::DotEnum(_)
            | ExprKind::Ident(_) => Ok(()),
        }
    }

    fn check_call_target(&mut self, callee: &Expr, span: Span) -> Result<(), Diagnostic> {
        match &callee.kind {
            ExprKind::Ident(name) => {
                if name == "print" || name == "println" {
                    return Err(self.err(
                        span,
                        "E5003",
                        format!("blocking builtin '{}' cannot be called inside @realtime", name),
                    ));
                }
                if !self.rt_fns.contains(name) {
                    return Err(self.err(
                        span,
                        "E5003",
                        format!(
                            "call to non-@realtime function '{}' inside @realtime",
                            name
                        ),
                    ));
                }
                Ok(())
            }
            ExprKind::Field { base, field } => {
                if let ExprKind::Ident(ty_name) = &base.kind {
                    if (ty_name == "String" && (field == "from" || field == "try_from"))
                        || ((ty_name == "Vec" || ty_name == "Box" || ty_name == "HashMap") && field == "new")
                    {
                        return Err(self.err(
                            span,
                            "E5001",
                            format!(
                                "heap-allocating call '{}.{}' is forbidden inside @realtime",
                                ty_name, field
                            ),
                        ));
                    }
                    let qual = format!("{}.{}", ty_name, field);
                    if self.rt_fns.contains(&qual) {
                        return Ok(());
                    }
                }
                self.check_expr(base)?;
                let receiver_is_heap = match &base.kind {
                    ExprKind::Ident(n) => self
                        .scopes
                        .iter()
                        .rev()
                        .find_map(|s| s.get(n))
                        .copied()
                        .unwrap_or(false),
                    _ => false,
                };
                if matches!(
                    field.as_str(),
                    "push" | "try_push" | "push_str" | "push_char" | "try_push_str"
                ) && (receiver_is_heap || !self.rt_any_methods.contains(field))
                {
                    return Err(self.err(
                        span,
                        "E5001",
                        format!(
                            "heap-allocating method '.{}()' is forbidden inside @realtime",
                            field
                        ),
                    ));
                }
                if matches!(
                    field.as_str(),
                    "len" | "cap" | "is_empty" | "as_str" | "as_span" | "slice"
                ) {
                    return Ok(());
                }
                if self.rt_any_methods.contains(field) {
                    return Ok(());
                }
                Err(self.err(
                    span,
                    "E5003",
                    format!(
                        "call to non-@realtime method '{}' inside @realtime",
                        field
                    ),
                ))
            }
            _ => self.check_expr(callee),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::RealtimeChecker;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn check(src: &str) -> Result<(), crate::diag::Diagnostic> {
        let tokens = Lexer::new("rt.cib", src).tokenize().unwrap();
        let prog = Parser::new("rt.cib", src, tokens).parse_program().unwrap();
        RealtimeChecker::new("rt.cib").check_program(&prog)
    }

    #[test]
    fn allows_pure_realtime_and_raw_escape_hatch() {
        let src = r#"
@realtime fn gain(x: f32, g: f32) -> f32 {
    return x * g;
}
@realtime fn mix(a: f32, b: f32, brw s: String) -> f32 {
    let n = s.len();
    var out = gain(a, 0.5) + gain(b, 0.5);
    @raw(mut out) {
        out = out * 1.0f;
    }
    if n == 0 { return 0.0; }
    return out;
}
fn main() -> i32 { return 0; }
"#;
        assert!(check(src).is_ok());
    }

    #[test]
    fn rejects_heap_alloc_e5001() {
        let src1 = r#"
@realtime fn bad() -> i32 {
    let _ = f"hi";
    return 0;
}
fn main() -> i32 { return 0; }
"#;
        assert_eq!(check(src1).unwrap_err().code, "E5001");

        let src2 = r#"
@realtime fn bad(mut v: Vec<i32>) {
    v.push(1);
}
fn main() -> i32 { return 0; }
"#;
        assert_eq!(check(src2).unwrap_err().code, "E5001");
    }

    #[test]
    fn rejects_implicit_free_e5002() {
        let src1 = r#"
@realtime fn bad(s: String) -> usize {
    return s.len();
}
fn main() -> i32 { return 0; }
"#;
        assert_eq!(check(src1).unwrap_err().code, "E5002");

        let src2 = r#"
struct Buf { data: Vec<i32>; }
@realtime fn bad(b: Buf) -> i32 { return 0; }
fn main() -> i32 { return 0; }
"#;
        assert_eq!(check(src2).unwrap_err().code, "E5002");

        let src3 = r#"
@realtime fn bad(brw s: String) {
    let _x: String = s;
}
fn main() -> i32 { return 0; }
"#;
        assert_eq!(check(src3).unwrap_err().code, "E5002");
    }

    #[test]
    fn rejects_non_realtime_call_e5003() {
        let src1 = r#"
fn helper() -> i32 { return 1; }
@realtime fn bad() -> i32 { return helper(); }
fn main() -> i32 { return 0; }
"#;
        assert_eq!(check(src1).unwrap_err().code, "E5003");

        let src2 = r#"
@realtime fn bad() { println("hi"); }
fn main() -> i32 { return 0; }
"#;
        assert_eq!(check(src2).unwrap_err().code, "E5003");
    }
}
