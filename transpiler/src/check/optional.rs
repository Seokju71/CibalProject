use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diag::Diagnostic;

#[derive(Debug, Clone)]
struct StructMeta {
    is_copy: bool,
    has_destroy: bool,
    super_name: Option<String>,
    fields: Vec<(String, TypeRef)>,
    span: Span,
}

#[allow(dead_code)]
pub struct OptionalChecker<'a> {
    file: &'a str,
    structs: HashMap<String, StructMeta>,
    enums: HashSet<String>,
    extern_types: HashSet<String>,
}

#[allow(dead_code)]
impl<'a> OptionalChecker<'a> {
    pub fn new(file: &'a str) -> Self {
        Self {
            file,
            structs: HashMap::new(),
            enums: HashSet::new(),
            extern_types: HashSet::new(),
        }
    }

    fn err(&self, span: Span, code: &'static str, msg: impl Into<String>) -> Diagnostic {
        Diagnostic::new(self.file, span.line, span.col, code, msg)
    }

    pub fn check_program(&mut self, prog: &Program) -> Result<(), Diagnostic> {
        self.enums.insert("AllocErr".to_string());
        for item in &prog.items {
            match item {
                Item::ExternType { name, .. } => {
                    self.extern_types.insert(name.clone());
                }
                Item::ExternStruct { name, fields, span } => {
                    let fs = fields.iter().map(|f| (f.name.clone(), f.ty.clone())).collect();
                    self.structs.insert(
                        name.clone(),
                        StructMeta {
                            is_copy: true,
                            has_destroy: false,
                            super_name: None,
                            fields: fs,
                            span: *span,
                        },
                    );
                }
                Item::Enum(e) => {
                    self.enums.insert(e.name.clone());
                }
                Item::Struct(s) => {
                    let fields = s
                        .fields
                        .iter()
                        .map(|f| (f.name.clone(), f.ty.clone()))
                        .collect();
                    self.structs.insert(
                        s.name.clone(),
                        StructMeta {
                            is_copy: s.is_copy,
                            has_destroy: s.destroy.is_some(),
                            super_name: s.super_name.clone(),
                            fields,
                            span: s.span,
                        },
                    );
                }
                _ => {}
            }
        }

        // Check @copy rules (E2007): no destroy block, all fields copyable
        let names: Vec<String> = self.structs.keys().cloned().collect();
        for name in names {
            let meta = self.structs.get(&name).unwrap().clone();
            if !meta.is_copy {
                continue;
            }
            if meta.has_destroy {
                return Err(self.err(
                    meta.span,
                    "E2007",
                    format!("copyable struct '{}' cannot have a destroy block", name),
                ));
            }
            for (fname, fty) in &meta.fields {
                if !self.is_copy_type(fty) {
                    return Err(self.err(
                        fty.span,
                        "E2007",
                        format!(
                            "copyable struct '{}' has non-copyable field '{}'",
                            name, fname
                        ),
                    ));
                }
            }
        }

        // Check Result field omission in struct literals (E2009)
        self.enums.insert("AllocErr".to_string());
        for item in &prog.items {
            match item {
                Item::Fn(f) => self.check_block(&f.body)?,
                Item::Test { body, .. } => self.check_block(body)?,
                Item::Impl(imp) => {
                    for m in &imp.methods {
                        self.check_block(&m.body)?;
                    }
                }
                Item::Struct(s) => {
                    if let Some(d) = &s.destroy {
                        self.check_block(d)?;
                    }
                }
                Item::Const(c) => self.check_expr(&c.value)?,
                _ => {}
            }
        }

        Ok(())
    }

    fn is_copy_type(&self, tr: &TypeRef) -> bool {
        match &tr.kind {
            TypeKind::Array { elem, .. } => self.is_copy_type(elem),
            TypeKind::Tuple(elems) => elems.iter().all(|e| self.is_copy_type(e)),
            TypeKind::Named { name, args } => match name.as_str() {
                "i8" | "i16" | "i32" | "i64" | "isize" | "u8" | "u16" | "u32" | "u64"
                | "usize" | "f32" | "f64" | "bool" | "char" | "str" | "rawptr" => true,
                "Result" => args.iter().all(|a| self.is_copy_type(a)),
                other if self.enums.contains(other) || self.extern_types.contains(other) => true,
                other => self
                    .structs
                    .get(other)
                    .map(|m| m.is_copy && !m.has_destroy)
                    .unwrap_or(false),
            },
        }
    }

    fn is_result_type(tr: &TypeRef) -> bool {
        matches!(&tr.kind, TypeKind::Named { name, .. } if name == "Result") && !tr.optional
    }

    fn all_fields(&self, struct_name: &str) -> Vec<(String, TypeRef)> {
        let mut chain = Vec::new();
        let mut cur = Some(struct_name.to_string());
        while let Some(name) = cur {
            if let Some(meta) = self.structs.get(&name) {
                chain.push(meta);
                cur = meta.super_name.clone();
            } else {
                break;
            }
        }
        chain.reverse();
        let mut out = Vec::new();
        for meta in chain {
            out.extend(meta.fields.clone());
        }
        out
    }

    fn check_block(&self, block: &Block) -> Result<(), Diagnostic> {
        for stmt in &block.stmts {
            self.check_stmt(stmt)?;
        }
        Ok(())
    }

    fn check_stmt(&self, stmt: &Stmt) -> Result<(), Diagnostic> {
        match stmt {
            Stmt::Let { init, .. } | Stmt::LetTuple { init, .. } => self.check_expr(init)?,
            Stmt::LetOrElse { value, diverge, .. } => {
                self.check_expr(value)?;
                self.check_stmt(diverge)?;
            }
            Stmt::LetElseErr { value, body, .. } => {
                self.check_expr(value)?;
                self.check_block(body)?;
            }
            Stmt::Borrow { init, .. } => self.check_expr(init)?,
            Stmt::Assign { target, value, .. } => {
                self.check_expr(target)?;
                self.check_expr(value)?;
            }
            Stmt::Expr(e) => self.check_expr(e)?,
            Stmt::Return { value, .. } => {
                if let Some(e) = value {
                    self.check_expr(e)?;
                }
            }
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
            }
            Stmt::IfLet { value, body, .. } => {
                self.check_expr(value)?;
                self.check_block(body)?;
            }
            Stmt::While { cond, body, .. } => {
                self.check_expr(cond)?;
                self.check_block(body)?;
            }
            Stmt::For {
                start, end, body, ..
            } => {
                self.check_expr(start)?;
                self.check_expr(end)?;
                self.check_block(body)?;
            }
            Stmt::ForEach { iter, body, .. } => {
                self.check_expr(iter)?;
                self.check_block(body)?;
            }
            Stmt::Defer { body, .. } => {
                self.check_block(body)?;
            }
            Stmt::Match { value, arms, .. } => {
                self.check_expr(value)?;
                for arm in arms {
                    self.check_block(&arm.body)?;
                }
            }
            Stmt::Block(b) => {
                self.check_block(b)?;
            }
            Stmt::Break(_) | Stmt::Continue(_) | Stmt::Raw(_) => {}
        }
        Ok(())
    }

    fn check_expr(&self, expr: &Expr) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::ObjLit { name, fields, .. } => {
                let provided: HashSet<&str> = fields.iter().map(|f| f.name.as_str()).collect();
                for (fname, fty) in self.all_fields(name) {
                    if Self::is_result_type(&fty) && !provided.contains(fname.as_str()) {
                        return Err(self.err(
                            expr.span,
                            "E2009",
                            format!("Result field '{}' must be explicitly initialized", fname),
                        ));
                    }
                }
                for f in fields {
                    self.check_expr(&f.value)?;
                }
            }
            ExprKind::Unary { expr: inner, .. } | ExprKind::Cast { expr: inner, .. } => {
                self.check_expr(inner)?;
            }
            ExprKind::InRange { value, start, end } => {
                self.check_expr(value)?;
                self.check_expr(start)?;
                self.check_expr(end)?;
            }
            ExprKind::Match { value, arms } => {
                self.check_expr(value)?;
                for arm in arms {
                    self.check_expr(&arm.value)?;
                }
            }
            ExprKind::Binary { lhs, rhs, .. } | ExprKind::OrElse { lhs, rhs } => {
                self.check_expr(lhs)?;
                self.check_expr(rhs)?;
            }
            ExprKind::Call { callee, args, .. } => {
                self.check_expr(callee)?;
                for a in args {
                    self.check_expr(a)?;
                }
            }
            ExprKind::SuperCall { args, .. } => {
                for a in args {
                    self.check_expr(a)?;
                }
            }
            ExprKind::Field { base, .. } => self.check_expr(base)?,
            ExprKind::Index { base, index } => {
                self.check_expr(base)?;
                self.check_expr(index)?;
            }
            ExprKind::FStr(parts) => {
                for p in parts {
                    if let InterpPart::Expr(e) = p {
                        self.check_expr(e)?;
                    }
                }
            }
            ExprKind::ArrayLit(elems) | ExprKind::Tuple(elems) => {
                for e in elems {
                    self.check_expr(e)?;
                }
            }
            ExprKind::Lambda {
                expr_body,
                block_body,
                ..
            } => {
                if let Some(e) = expr_body {
                    self.check_expr(e)?;
                }
                if let Some(b) = block_body {
                    self.check_block(b)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::types::TypeChecker;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn parse_src(path: &str) -> Program {
        let src = std::fs::read_to_string(path).unwrap();
        let tokens = Lexer::new(path, &src).tokenize().unwrap();
        Parser::new(path, &src, tokens).parse_program().unwrap()
    }

    #[test]
    fn stage5_fail_fixtures_match_expected_codes() {
        for (path, expected) in [
            ("../examples/fail/fail_copy_moveonly_field.cib", "E2007"),
            ("../examples/fail/fail_result_omit.cib", "E2009"),
        ] {
            let prog = parse_src(path);
            let err = OptionalChecker::new(path).check_program(&prog).unwrap_err();
            assert_eq!(err.code, expected, "for {}: {}", path, err);
        }

        for (path, expected) in [
            ("../examples/fail/fail_iflet_nonoptional.cib", "E2004"),
            ("../examples/fail/fail_iflet_ok_nonresult.cib", "E2006"),
        ] {
            let prog = parse_src(path);
            let err = TypeChecker::new(path).check_program(&prog).unwrap_err();
            assert_eq!(err.code, expected, "for {}: {}", path, err);
        }
    }

    #[test]
    fn stage5_copy_with_destroy_is_e2007() {
        let src = "@copy struct Bad { x: i32; destroy { } } fn main() -> i32 { return 0; }";
        let tokens = Lexer::new("t.cib", src).tokenize().unwrap();
        let prog = Parser::new("t.cib", src, tokens).parse_program().unwrap();
        let err = OptionalChecker::new("t.cib").check_program(&prog).unwrap_err();
        assert_eq!(err.code, "E2007");
    }

    #[test]
    fn stage5_pass_fixtures_ok() {
        for path in [
            "../examples/pass/pass_optional.cib",
            "../examples/pass/pass_result.cib",
            "../examples/pass/pass_copy_struct.cib",
        ] {
            let prog = parse_src(path);
            TypeChecker::new(path).check_program(&prog).unwrap();
            OptionalChecker::new(path).check_program(&prog).unwrap();
        }
    }

    #[test]
    fn move_only_payload_is_now_allowed() {
        let prog = parse_src("../examples/pass/pass_move_payload.cib");
        TypeChecker::new("pass_move_payload.cib")
            .check_program(&prog)
            .unwrap();
        OptionalChecker::new("pass_move_payload.cib")
            .check_program(&prog)
            .unwrap();
    }
}
