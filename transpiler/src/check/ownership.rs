use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diag::Diagnostic;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BindState {
    /// Owned immutable (`let`)
    OwnLet,
    /// Owned mutable (`var`)
    OwnVar,
    /// Shared borrow (`brw`)
    Shared,
    /// Unique borrow (`mut`)
    Unique,
    /// Permanently moved
    Moved,
}

#[derive(Debug, Clone)]
struct BorrowEntry {
    /// Target path being borrowed (e.g., "x" or "s.x")
    target: String,
    /// True if mutable (`mut`), false if shared (`brw`)
    is_mut: bool,
    /// Scope depth where this borrow was introduced (released on scope exit)
    scope_depth: usize,
    /// If this borrow backs a `Span<T>` view variable, stores that variable's name
    span_owner: Option<String>,
}

#[allow(dead_code)]
pub struct OwnershipChecker<'a> {
    file: &'a str,
    scopes: Vec<HashMap<String, BindState>>,
    borrows: Vec<BorrowEntry>,
    borrowed_params: HashSet<String>,
    in_destroy: bool,
    fn_param_modes: HashMap<String, Vec<ParamKind>>,
    method_param_modes: HashMap<String, Vec<ParamKind>>,
    fn_span_ret_params: HashMap<String, Vec<usize>>,
    method_span_ret_params: HashMap<String, Vec<usize>>,
}

#[allow(dead_code)]
impl<'a> OwnershipChecker<'a> {
    pub fn new(file: &'a str) -> Self {
        Self {
            file,
            scopes: Vec::new(),
            borrows: Vec::new(),
            borrowed_params: HashSet::new(),
            in_destroy: false,
            fn_param_modes: HashMap::new(),
            method_param_modes: HashMap::new(),
            fn_span_ret_params: HashMap::new(),
            method_span_ret_params: HashMap::new(),
        }
    }

    pub fn set_imported_span_ret_params(
        &mut self,
        fns: HashMap<String, Vec<usize>>,
        methods: HashMap<String, Vec<usize>>,
    ) {
        self.fn_span_ret_params.extend(fns);
        self.method_span_ret_params.extend(methods);
    }

    pub fn span_ret_param_indices(f: &FnDecl) -> Vec<usize> {
        let returns_span = f
            .ret_ty
            .as_ref()
            .map(Self::type_contains_span)
            .unwrap_or(false);
        if !returns_span {
            return Vec::new();
        }
        let mut idxs = Vec::new();
        for (i, p) in f.params.iter().enumerate() {
            let is_span_param = p
                .ty
                .as_ref()
                .map(Self::type_contains_span)
                .unwrap_or(false);
            if matches!(
                p.kind,
                ParamKind::Brw | ParamKind::Mut | ParamKind::SelfRef | ParamKind::SelfMut
            ) || is_span_param
            {
                idxs.push(i);
            }
        }
        idxs
    }

    fn type_contains_span(ty: &TypeRef) -> bool {
        match &ty.kind {
            TypeKind::Named { name, args } => {
                if name == "Span" {
                    return true;
                }
                args.iter().any(Self::type_contains_span)
            }
            TypeKind::Array { elem, .. } => Self::type_contains_span(elem),
            TypeKind::Tuple(elems) => elems.iter().any(Self::type_contains_span),
        }
    }

    fn err(&self, span: Span, code: &'static str, msg: impl Into<String>) -> Diagnostic {
        Diagnostic::new(self.file, span.line, span.col, code, msg)
    }

    fn collect_param_modes(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::Fn(f) => {
                    let modes: Vec<ParamKind> = f.params.iter().map(|p| p.kind).collect();
                    self.fn_param_modes.insert(f.name.clone(), modes);
                    let idxs = Self::span_ret_param_indices(f);
                    if !idxs.is_empty() {
                        self.fn_span_ret_params.insert(f.name.clone(), idxs);
                    }
                }
                Item::Impl(imp) => {
                    for m in &imp.methods {
                        let modes: Vec<ParamKind> = m.params.iter().map(|p| p.kind).collect();
                        self.method_param_modes.insert(m.name.clone(), modes);
                        let idxs = Self::span_ret_param_indices(m);
                        if !idxs.is_empty() {
                            self.method_span_ret_params.insert(m.name.clone(), idxs);
                        }
                    }
                }
                Item::Cfg { item: inner, .. } => {
                    self.collect_param_modes(std::slice::from_ref(inner.as_ref()));
                }
                _ => {}
            }
        }
    }

    pub fn check_program(&mut self, prog: &Program) -> Result<(), Diagnostic> {
        self.collect_param_modes(&prog.items);
        for item in &prog.items {
            match item {
                Item::Fn(f) => self.check_fn(f, None)?,
                Item::Test { body, .. } => {
                    self.scopes.clear();
                    self.borrows.clear();
                    self.in_destroy = false;
                    self.scopes.push(HashMap::new());
                    self.check_stmts(&body.stmts)?;
                    self.scopes.clear();
                    self.borrows.clear();
                }
                Item::Impl(imp) => {
                    for m in &imp.methods {
                        self.check_fn(m, Some(&imp.target_name))?;
                    }
                }
                Item::Enum(e) => {
                    for v in &e.variants {
                        if let Some(payload) = &v.payload {
                            if Self::type_contains_span(payload) {
                                return Err(self.err(
                                    v.span,
                                    "E3008",
                                    format!(
                                        "Span<T> cannot be stored in enum variant '{}.{}' without lifetime parameters",
                                        e.name, v.name
                                    ),
                                ));
                            }
                        }
                    }
                }
                Item::Struct(s) => {
                    for f in &s.fields {
                        if Self::type_contains_span(&f.ty) {
                            return Err(self.err(
                                f.span,
                                "E3008",
                                format!(
                                    "Span<T> cannot be stored in struct field '{}.{}' without lifetime parameters",
                                    s.name, f.name
                                ),
                            ));
                        }
                    }
                    if let Some(dtor) = &s.destroy {
                        self.scopes.clear();
                        self.borrows.clear();
                        self.in_destroy = true;
                        let mut scope = HashMap::new();
                        scope.insert("self".into(), BindState::OwnVar);
                        self.scopes.push(scope);
                        self.check_stmts(&dtor.stmts)?;
                        self.in_destroy = false;
                        self.scopes.clear();
                        self.borrows.clear();
                    }
                }
                Item::Cfg { item, .. } => {
                    let sub = Program {
                        items: vec![(**item).clone()],
                    };
                    self.check_program(&sub)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn check_fn(&mut self, f: &FnDecl, _owner: Option<&str>) -> Result<(), Diagnostic> {
        self.scopes.clear();
        self.borrows.clear();
        self.borrowed_params.clear();
        self.in_destroy = false;
        let mut fn_scope = HashMap::new();
        for p in &f.params {
            let st = match p.kind {
                ParamKind::SelfRef | ParamKind::Brw => BindState::Shared,
                ParamKind::SelfMut | ParamKind::Mut => BindState::Unique,
                ParamKind::Value => BindState::OwnLet,
            };
            let is_span_param = p
                .ty
                .as_ref()
                .map(|t| matches!(&t.kind, TypeKind::Named { name, .. } if name == "Span"))
                .unwrap_or(false);
            if matches!(
                p.kind,
                ParamKind::SelfRef | ParamKind::SelfMut | ParamKind::Brw | ParamKind::Mut
            ) || is_span_param
            {
                self.borrowed_params.insert(p.name.clone());
            }
            fn_scope.insert(p.name.clone(), st);
        }
        self.scopes.push(fn_scope);
        self.check_stmts(&f.body.stmts)?;
        self.scopes.clear();
        self.borrows.clear();
        self.borrowed_params.clear();
        Ok(())
    }

    fn current_depth(&self) -> usize {
        self.scopes.len()
    }

    fn lookup_state(&self, name: &str) -> Option<BindState> {
        let root = Self::root_ident(name);
        for scope in self.scopes.iter().rev() {
            if let Some(st) = scope.get(root) {
                return Some(*st);
            }
        }
        None
    }

    fn lookup_scope_depth(&self, name: &str) -> Option<usize> {
        let root = Self::root_ident(name);
        for (idx, scope) in self.scopes.iter().enumerate().rev() {
            if scope.contains_key(root) {
                return Some(idx + 1);
            }
        }
        None
    }

    fn set_state(&mut self, name: &str, new_state: BindState) {
        let root = Self::root_ident(name);
        for scope in self.scopes.iter_mut().rev() {
            if let Some(st) = scope.get_mut(root) {
                *st = new_state;
                return;
            }
        }
    }

    fn root_ident(path: &str) -> &str {
        path.split('.').next().unwrap_or(path)
    }

    fn paths_overlap(a: &str, b: &str) -> bool {
        if a == b {
            return true;
        }
        if a.starts_with(b) && a.as_bytes().get(b.len()) == Some(&b'.') {
            return true;
        }
        if b.starts_with(a) && b.as_bytes().get(a.len()) == Some(&b'.') {
            return true;
        }
        false
    }

    fn has_any_borrow(&self, path: &str) -> bool {
        self.borrows.iter().any(|b| Self::paths_overlap(&b.target, path))
    }

    fn has_span_borrow(&self, path: &str) -> bool {
        self.borrows
            .iter()
            .any(|b| b.span_owner.is_some() && Self::paths_overlap(&b.target, path))
    }

    fn lookup_span_origins(&self, span_var: &str) -> Vec<String> {
        let mut out = Vec::new();
        for b in self.borrows.iter().rev() {
            if b.span_owner.as_deref() == Some(span_var) && !out.contains(&b.target) {
                out.push(b.target.clone());
            }
        }
        out
    }

    fn resolve_span_origins(&self, expr: &Expr) -> Vec<String> {
        match &expr.kind {
            ExprKind::Call { callee, args, .. } => match &callee.kind {
                ExprKind::Field { base, field } => {
                    if field == "as_span" {
                        if let Some(p) = Self::extract_path(base) {
                            return vec![p];
                        }
                    }
                    if field == "slice" {
                        if let Some(p) = Self::extract_path(base) {
                            let origins = self.lookup_span_origins(&p);
                            if !origins.is_empty() {
                                return origins;
                            }
                            return vec![p];
                        }
                    }
                    // Module-qualified function call: mod_alias.fn(args...)
                    if let ExprKind::Ident(mod_name) = &base.kind {
                        let qname = format!("{}.{}", mod_name, field);
                        if let Some(idxs) = self.fn_span_ret_params.get(&qname) {
                            let mut out = Vec::new();
                            for &i in idxs {
                                if let Some(arg) = args.get(i) {
                                    let sub = self.resolve_span_origins(arg);
                                    if !sub.is_empty() {
                                        for s in sub {
                                            if !out.contains(&s) {
                                                out.push(s);
                                            }
                                        }
                                    } else if let Some(p) = Self::extract_path(arg) {
                                        if !out.contains(&p) {
                                            out.push(p);
                                        }
                                    }
                                }
                            }
                            if !out.is_empty() {
                                return out;
                            }
                        }
                    }
                    // Method call: receiver.method(args...) where params[0] is self
                    if let Some(idxs) = self.method_span_ret_params.get(field) {
                        let mut out = Vec::new();
                        for &i in idxs {
                            let src_expr = if i == 0 { base.as_ref() } else {
                                match args.get(i - 1) {
                                    Some(a) => a,
                                    None => continue,
                                }
                            };
                            let sub = self.resolve_span_origins(src_expr);
                            if !sub.is_empty() {
                                for s in sub {
                                    if !out.contains(&s) {
                                        out.push(s);
                                    }
                                }
                            } else if let Some(p) = Self::extract_path(src_expr) {
                                if !out.contains(&p) {
                                    out.push(p);
                                }
                            }
                        }
                        if !out.is_empty() {
                            return out;
                        }
                    }
                    Vec::new()
                }
                ExprKind::Ident(fn_name) => {
                    let mut out = Vec::new();
                    if let Some(idxs) = self.fn_span_ret_params.get(fn_name) {
                        for &i in idxs {
                            if let Some(arg) = args.get(i) {
                                let sub = self.resolve_span_origins(arg);
                                if !sub.is_empty() {
                                    for s in sub {
                                        if !out.contains(&s) {
                                            out.push(s);
                                        }
                                    }
                                } else if let Some(p) = Self::extract_path(arg) {
                                    if !out.contains(&p) {
                                        out.push(p);
                                    }
                                }
                            }
                        }
                    }
                    out
                }
                _ => Vec::new(),
            },
            ExprKind::Ident(n) => self.lookup_span_origins(n),
            ExprKind::Unary {
                op: UnOp::Mov,
                expr: inner,
            } => Self::extract_path(inner)
                .map(|p| self.lookup_span_origins(&p))
                .unwrap_or_default(),
            _ => Vec::new(),
        }
    }

    fn has_unique_borrow(&self, path: &str) -> bool {
        self.borrows
            .iter()
            .any(|b| b.is_mut && Self::paths_overlap(&b.target, path))
    }

    fn extract_path(expr: &Expr) -> Option<String> {
        match &expr.kind {
            ExprKind::Ident(n) => Some(n.clone()),
            ExprKind::Field { base, field } => {
                let b = Self::extract_path(base)?;
                Some(format!("{}.{}", b, field))
            }
            ExprKind::Index { base, .. } => Self::extract_path(base),
            _ => None,
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        let depth = self.current_depth();
        self.borrows.retain(|b| b.scope_depth < depth);
        self.scopes.pop();
    }

    fn snapshot_moved(&self) -> HashSet<String> {
        let mut out = HashSet::new();
        for scope in &self.scopes {
            for (k, v) in scope {
                if *v == BindState::Moved {
                    out.insert(k.clone());
                }
            }
        }
        out
    }

    fn restore_moved(&mut self, moved: &HashSet<String>, base: &HashSet<String>) {
        for scope in &mut self.scopes {
            for (k, v) in scope.iter_mut() {
                if moved.contains(k) {
                    *v = BindState::Moved;
                } else if !base.contains(k) && *v == BindState::Moved {
                    // keep conservative only when requested
                }
            }
        }
    }

    fn reset_from_snapshot(
        &mut self,
        snap: &Vec<HashMap<String, BindState>>,
        borrows_snap: &[BorrowEntry],
    ) {
        self.scopes = snap.clone();
        self.borrows = borrows_snap.to_vec();
    }

    fn check_stmts(&mut self, stmts: &[Stmt]) -> Result<(), Diagnostic> {
        for stmt in stmts {
            self.check_stmt(stmt)?;
        }
        Ok(())
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Result<(), Diagnostic> {
        match stmt {
            Stmt::Let {
                is_var, name, init, ..
            } => {
                self.check_expr(init)?;
                if !is_var && name == "_" {
                    // Explicit discard: no binding created
                } else {
                    for origin in self.resolve_span_origins(init) {
                        let depth = self.current_depth();
                        self.borrows.push(BorrowEntry {
                            target: origin,
                            is_mut: false,
                            scope_depth: depth,
                            span_owner: Some(name.clone()),
                        });
                    }
                    let st = if *is_var {
                        BindState::OwnVar
                    } else {
                        BindState::OwnLet
                    };
                    self.scopes.last_mut().unwrap().insert(name.clone(), st);
                }
            }
            Stmt::LetTuple {
                is_var,
                names,
                init,
                ..
            } => {
                self.check_expr(init)?;
                let st = if *is_var {
                    BindState::OwnVar
                } else {
                    BindState::OwnLet
                };
                for n in names {
                    if n != "_" {
                        self.scopes.last_mut().unwrap().insert(n.clone(), st);
                    }
                }
            }
            Stmt::LetOrElse {
                is_var,
                name,
                value,
                diverge,
                ..
            } => {
                self.check_expr(value)?;
                self.check_stmt(diverge)?;
                if !is_var && name == "_" {
                } else {
                    let st = if *is_var {
                        BindState::OwnVar
                    } else {
                        BindState::OwnLet
                    };
                    self.scopes.last_mut().unwrap().insert(name.clone(), st);
                }
            }
            Stmt::LetElseErr {
                is_var,
                name,
                value,
                err_name,
                body,
                ..
            } => {
                self.check_expr(value)?;
                let base_scopes = self.scopes.clone();
                let base_borrows = self.borrows.clone();
                let base_moved = self.snapshot_moved();
                self.push_scope();
                if err_name != "_" {
                    self.scopes
                        .last_mut()
                        .unwrap()
                        .insert(err_name.clone(), BindState::OwnLet);
                }
                self.check_stmts(&body.stmts)?;
                self.pop_scope();
                self.reset_from_snapshot(&base_scopes, &base_borrows);
                self.restore_moved(&base_moved, &base_moved);
                if !is_var && name == "_" {
                } else {
                    let st = if *is_var {
                        BindState::OwnVar
                    } else {
                        BindState::OwnLet
                    };
                    self.scopes.last_mut().unwrap().insert(name.clone(), st);
                }
            }
            Stmt::Borrow {
                is_mut,
                name,
                init,
                span,
            } => {
                if let Some(path) = Self::extract_path(init) {
                    let st = self.lookup_state(&path);
                    if st == Some(BindState::Moved) {
                        return Err(self.err(
                            init.span,
                            "E3006",
                            format!("use of moved value '{}'", Self::root_ident(&path)),
                        ));
                    }
                    if *is_mut {
                        if self.has_any_borrow(&path) {
                            return Err(self.err(
                                *span,
                                "E3005",
                                format!("cannot borrow '{}' as mutable while borrowed", path),
                            ));
                        }
                        if matches!(st, Some(BindState::OwnLet | BindState::Shared)) {
                            return Err(self.err(
                                *span,
                                "E3005",
                                format!("cannot borrow immutable binding '{}' as mutable", path),
                            ));
                        }
                    } else if self.has_unique_borrow(&path) {
                        return Err(self.err(
                            *span,
                            "E3005",
                            format!("cannot borrow '{}' while mutably borrowed", path),
                        ));
                    }
                    let depth = self.current_depth();
                    self.borrows.push(BorrowEntry {
                        target: path,
                        is_mut: *is_mut,
                        scope_depth: depth,
                        span_owner: None,
                    });
                } else {
                    self.check_expr(init)?;
                }
                let bind_st = if *is_mut {
                    BindState::Unique
                } else {
                    BindState::Shared
                };
                self.scopes.last_mut().unwrap().insert(name.clone(), bind_st);
            }
            Stmt::Assign {
                target,
                value,
                span,
            } => {
                if self.in_destroy && matches!(&target.kind, ExprKind::Ident(n) if n == "self") {
                    return Err(self.err(
                        *span,
                        "E3002",
                        "cannot reassign 'self' inside destroy block",
                    ));
                }
                self.check_expr(value)?;
                for origin in self.resolve_span_origins(value) {
                    if matches!(target.kind, ExprKind::Field { .. }) {
                        return Err(self.err(
                            *span,
                            "E3008",
                            format!(
                                "cannot store Span view referencing '{}' in a struct field",
                                origin
                            ),
                        ));
                    }
                    if let Some(dst_path) = Self::extract_path(target) {
                        if let (Some(dst_depth), Some(src_depth)) = (
                            self.lookup_scope_depth(&dst_path),
                            self.lookup_scope_depth(&origin),
                        ) {
                            if src_depth > dst_depth {
                                return Err(self.err(
                                    *span,
                                    "E3008",
                                    format!(
                                        "cannot assign Span view referencing shorter-lived binding '{}' to '{}'",
                                        origin, dst_path
                                    ),
                                ));
                            }
                            self.borrows.push(BorrowEntry {
                                target: origin,
                                is_mut: false,
                                scope_depth: dst_depth,
                                span_owner: Some(dst_path.clone()),
                            });
                        }
                    }
                }
                if let Some(path) = Self::extract_path(target) {
                    if self.lookup_state(&path) == Some(BindState::Moved) {
                        return Err(self.err(
                            target.span,
                            "E3006",
                            format!("use of moved value '{}'", Self::root_ident(&path)),
                        ));
                    }
                    if self.has_any_borrow(&path) {
                        return Err(self.err(
                            *span,
                            "E3008",
                            format!("cannot move or assign '{}' while borrowed", path),
                        ));
                    }
                } else {
                    self.check_expr(target)?;
                }
            }
            Stmt::Expr(e) => {
                self.check_expr(e)?;
            }
            Stmt::Return { value, span } => {
                if let Some(e) = value {
                    self.check_expr(e)?;
                    for origin in self.resolve_span_origins(e) {
                        let root = Self::root_ident(&origin);
                        if !self.borrowed_params.contains(root) {
                            return Err(self.err(
                                *span,
                                "E3008",
                                format!(
                                    "cannot return Span view referencing local or owned binding '{}'",
                                    root
                                ),
                            ));
                        }
                    }
                }
            }
            Stmt::Break(_) | Stmt::Continue(_) => {}
            Stmt::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                self.check_expr(cond)?;
                let base_scopes = self.scopes.clone();
                let base_borrows = self.borrows.clone();
                let base_moved = self.snapshot_moved();

                self.push_scope();
                self.check_stmts(&then_block.stmts)?;
                self.pop_scope();
                let then_moved = self.snapshot_moved();

                self.reset_from_snapshot(&base_scopes, &base_borrows);
                let else_moved = if let Some(eb) = else_block {
                    self.push_scope();
                    self.check_stmts(&eb.stmts)?;
                    self.pop_scope();
                    self.snapshot_moved()
                } else {
                    base_moved.clone()
                };

                self.reset_from_snapshot(&base_scopes, &base_borrows);
                let merged: HashSet<String> = then_moved.union(&else_moved).cloned().collect();
                self.restore_moved(&merged, &base_moved);
            }
            Stmt::IfLet {
                is_mut,
                name,
                value,
                body,
                span,
                ..
            } => {
                if let Some(path) = Self::extract_path(value) {
                    if self.lookup_state(&path) == Some(BindState::Moved) {
                        return Err(self.err(
                            value.span,
                            "E3006",
                            format!("use of moved value '{}'", Self::root_ident(&path)),
                        ));
                    }
                    if *is_mut && self.has_any_borrow(&path) {
                        return Err(self.err(
                            *span,
                            "E3005",
                            format!("cannot borrow '{}' as mutable while borrowed", path),
                        ));
                    }
                    if !*is_mut && self.has_unique_borrow(&path) {
                        return Err(self.err(
                            *span,
                            "E3005",
                            format!("cannot borrow '{}' while mutably borrowed", path),
                        ));
                    }
                    let base_scopes = self.scopes.clone();
                    let base_borrows = self.borrows.clone();
                    let base_moved = self.snapshot_moved();

                    self.push_scope();
                    let depth = self.current_depth();
                    self.borrows.push(BorrowEntry {
                        target: path,
                        is_mut: *is_mut,
                        scope_depth: depth,
                        span_owner: None,
                    });
                    let bind_st = if *is_mut {
                        BindState::Unique
                    } else {
                        BindState::Shared
                    };
                    self.scopes.last_mut().unwrap().insert(name.clone(), bind_st);
                    self.check_stmts(&body.stmts)?;
                    self.pop_scope();
                    let body_moved = self.snapshot_moved();

                    self.reset_from_snapshot(&base_scopes, &base_borrows);
                    self.restore_moved(&body_moved, &base_moved);
                } else {
                    self.check_expr(value)?;
                    self.push_scope();
                    let bind_st = if *is_mut {
                        BindState::Unique
                    } else {
                        BindState::Shared
                    };
                    self.scopes.last_mut().unwrap().insert(name.clone(), bind_st);
                    self.check_stmts(&body.stmts)?;
                    self.pop_scope();
                }
            }
            Stmt::While { cond, body, .. } => {
                self.check_expr(cond)?;
                let base_scopes = self.scopes.clone();
                let base_borrows = self.borrows.clone();
                let base_moved = self.snapshot_moved();

                self.push_scope();
                self.check_stmts(&body.stmts)?;
                self.pop_scope();
                let body_moved = self.snapshot_moved();

                self.reset_from_snapshot(&base_scopes, &base_borrows);
                self.restore_moved(&body_moved, &base_moved);
            }
            Stmt::For {
                var,
                start,
                end,
                body,
                ..
            } => {
                self.check_expr(start)?;
                self.check_expr(end)?;
                let base_scopes = self.scopes.clone();
                let base_borrows = self.borrows.clone();
                let base_moved = self.snapshot_moved();

                self.push_scope();
                if var != "_" {
                    self.scopes
                        .last_mut()
                        .unwrap()
                        .insert(var.clone(), BindState::OwnLet);
                }
                self.check_stmts(&body.stmts)?;
                self.pop_scope();
                let body_moved = self.snapshot_moved();

                self.reset_from_snapshot(&base_scopes, &base_borrows);
                self.restore_moved(&body_moved, &base_moved);
            }
            Stmt::ForEach {
                index_var,
                is_mut,
                var,
                iter,
                body,
                span,
            } => {
                self.check_expr(iter)?;
                if *is_mut {
                    if let ExprKind::Ident(n) = &iter.kind {
                        if let Some(st) = self.lookup_state(n) {
                            if !matches!(st, BindState::OwnVar | BindState::Unique) {
                                return Err(self.err(
                                    *span,
                                    "E3002",
                                    format!(
                                        "cannot mutably iterate over immutable binding '{}'; declare it with 'var'",
                                        n
                                    ),
                                ));
                            }
                        }
                    }
                }
                let base_scopes = self.scopes.clone();
                let base_borrows = self.borrows.clone();
                let base_moved = self.snapshot_moved();

                self.push_scope();
                if let Some(iv) = index_var {
                    if iv != "_" {
                        self.scopes
                            .last_mut()
                            .unwrap()
                            .insert(iv.clone(), BindState::OwnLet);
                    }
                }
                if var != "_" {
                    self.scopes.last_mut().unwrap().insert(
                        var.clone(),
                        if *is_mut {
                            BindState::Unique
                        } else {
                            BindState::Shared
                        },
                    );
                }
                self.check_stmts(&body.stmts)?;
                self.pop_scope();
                let body_moved = self.snapshot_moved();

                self.reset_from_snapshot(&base_scopes, &base_borrows);
                self.restore_moved(&body_moved, &base_moved);
            }
            Stmt::Defer { body, .. } => {
                self.push_scope();
                self.check_stmts(&body.stmts)?;
                self.pop_scope();
            }
            Stmt::Match { value, arms, .. } => {
                self.check_expr(value)?;
                let base_scopes = self.scopes.clone();
                let base_borrows = self.borrows.clone();
                let base_moved = self.snapshot_moved();
                let mut merged_moved: HashSet<String> = HashSet::new();
                for arm in arms {
                    self.reset_from_snapshot(&base_scopes, &base_borrows);
                    self.push_scope();
                    match &arm.pat {
                        MatchPat::Some(n) | MatchPat::Ok(n) | MatchPat::Err(n) => {
                            self.scopes.last_mut().unwrap().insert(n.clone(), BindState::Shared);
                        }
                        MatchPat::EnumPayload { binding, .. } if binding != "_" => {
                            self.scopes.last_mut().unwrap().insert(binding.clone(), BindState::Shared);
                        }
                        _ => {}
                    }
                    if let Some(g) = &arm.guard {
                        self.check_expr(g)?;
                    }
                    self.check_stmts(&arm.body.stmts)?;
                    self.pop_scope();
                    let arm_moved = self.snapshot_moved();
                    merged_moved.extend(arm_moved);
                }
                self.reset_from_snapshot(&base_scopes, &base_borrows);
                self.restore_moved(&merged_moved, &base_moved);
            }
            Stmt::Block(b) => {
                self.push_scope();
                self.check_stmts(&b.stmts)?;
                self.pop_scope();
            }
            Stmt::Raw(raw) => {
                self.check_raw_captures(raw)?;
            }
        }
        Ok(())
    }

    fn check_raw_captures(&mut self, raw: &RawBlock) -> Result<(), Diagnostic> {
        for cap in &raw.captures {
            let st = self.lookup_state(&cap.name);
            if cap.mode == RawCapMode::Out {
                if self.has_any_borrow(&cap.name) {
                    return Err(self.err(
                        cap.span,
                        "E3008",
                        format!("cannot move or assign '{}' while borrowed", cap.name),
                    ));
                }
                if !matches!(st, Some(BindState::OwnVar | BindState::Moved)) {
                    return Err(self.err(
                        cap.span,
                        "E3007",
                        format!("out capture requires a mutable owned binding ('var'), found '{}'", cap.name),
                    ));
                }
                self.set_state(&cap.name, BindState::OwnVar);
                continue;
            }
            if st == Some(BindState::Moved) {
                return Err(self.err(
                    cap.span,
                    "E3006",
                    format!("use of moved value '{}'", cap.name),
                ));
            }
            match cap.mode {
                RawCapMode::Val | RawCapMode::Out => {}
                RawCapMode::Brw => {
                    if self.has_unique_borrow(&cap.name) {
                        return Err(self.err(
                            cap.span,
                            "E3005",
                            format!("cannot borrow '{}' while mutably borrowed", cap.name),
                        ));
                    }
                }
                RawCapMode::Mut => {
                    if self.has_any_borrow(&cap.name) {
                        return Err(self.err(
                            cap.span,
                            "E3005",
                            format!("cannot borrow '{}' as mutable while borrowed", cap.name),
                        ));
                    }
                    if !matches!(st, Some(BindState::OwnVar | BindState::Unique)) {
                        return Err(self.err(
                            cap.span,
                            "E3005",
                            format!("cannot borrow immutable binding '{}' as mutable", cap.name),
                        ));
                    }
                }
                RawCapMode::Mov => {
                    if self.in_destroy && (cap.name == "self" || cap.name.starts_with("self.")) {
                        return Err(self.err(
                            cap.span,
                            "E3007",
                            "cannot move 'self' or its field inside destroy block",
                        ));
                    }
                    if self.has_any_borrow(&cap.name) {
                        return Err(self.err(
                            cap.span,
                            "E3008",
                            format!("cannot move or assign '{}' while borrowed", cap.name),
                        ));
                    }
                    if st != Some(BindState::OwnVar) {
                        return Err(self.err(
                            cap.span,
                            "E3007",
                            format!(
                                "mov requires a mutable owned binding ('var'), found '{}'",
                                cap.name
                            ),
                        ));
                    }
                    self.set_state(&cap.name, BindState::Moved);
                }
            }
        }
        Ok(())
    }

    fn check_call_aliasing(
        &self,
        callee: &Expr,
        args: &[Expr],
        span: Span,
    ) -> Result<(), Diagnostic> {
        // Collect (path, is_mut) pairs for call-site aliasing checks.
        let mut borrows_at_call: Vec<(String, bool)> = Vec::new();
        match &callee.kind {
            ExprKind::Ident(name) => {
                if let Some(modes) = self.fn_param_modes.get(name) {
                    for (a, &mode) in args.iter().zip(modes.iter()) {
                        if matches!(mode, ParamKind::Mut | ParamKind::Brw) {
                            if let Some(path) = Self::extract_path(a) {
                                borrows_at_call.push((path, mode == ParamKind::Mut));
                            }
                        }
                    }
                }
            }
            ExprKind::Field { base, field } => {
                if let Some(modes) = self.method_param_modes.get(field) {
                    let mut arg_iter = args.iter();
                    let mut mode_iter = modes.iter().copied();
                    if let Some(first_mode) = mode_iter.next() {
                        if matches!(first_mode, ParamKind::SelfRef | ParamKind::SelfMut) {
                            if let Some(recv_path) = Self::extract_path(base) {
                                borrows_at_call
                                    .push((recv_path, first_mode == ParamKind::SelfMut));
                            }
                        } else if let Some(a) = arg_iter.next() {
                            if matches!(first_mode, ParamKind::Mut | ParamKind::Brw) {
                                if let Some(path) = Self::extract_path(a) {
                                    borrows_at_call.push((path, first_mode == ParamKind::Mut));
                                }
                            }
                        }
                    }
                    for (a, mode) in arg_iter.zip(mode_iter) {
                        if matches!(mode, ParamKind::Mut | ParamKind::Brw) {
                            if let Some(path) = Self::extract_path(a) {
                                borrows_at_call.push((path, mode == ParamKind::Mut));
                            }
                        }
                    }
                }
            }
            _ => {}
        }

        for i in 0..borrows_at_call.len() {
            for j in (i + 1)..borrows_at_call.len() {
                let (p1, m1) = &borrows_at_call[i];
                let (p2, m2) = &borrows_at_call[j];
                if (*m1 || *m2) && Self::paths_overlap(p1, p2) {
                    return Err(self.err(
                        span,
                        "E3005",
                        format!(
                            "cannot alias mutable borrow '{}' with '{}' in the same call",
                            p1, p2
                        ),
                    ));
                }
            }
        }
        Ok(())
    }

    fn check_expr(&mut self, expr: &Expr) -> Result<(), Diagnostic> {
        match &expr.kind {
            ExprKind::FStr(parts) => {
                for p in parts {
                    if let InterpPart::Expr(e) = p {
                        self.check_expr(e)?;
                    }
                }
            }
            ExprKind::Int(_)
            | ExprKind::Float(_)
            | ExprKind::Char(_)
            | ExprKind::Str(_)
            | ExprKind::Bool(_)
            | ExprKind::Nil
            | ExprKind::DotEnum(_) => {}
            ExprKind::Ident(name) => {
                if self.lookup_state(name) == Some(BindState::Moved) {
                    return Err(self.err(
                        expr.span,
                        "E3006",
                        format!("use of moved value '{}'", name),
                    ));
                }
            }
            ExprKind::Unary {
                op: UnOp::Mov,
                expr: inner,
            } => {
                let Some(path) = Self::extract_path(inner) else {
                    return Err(self.err(
                        expr.span,
                        "E3007",
                        "mov requires a mutable owned binding ('var')",
                    ));
                };
                if self.in_destroy && (path == "self" || path.starts_with("self.")) {
                    return Err(self.err(
                        expr.span,
                        "E3007",
                        "cannot move 'self' or its field inside destroy block",
                    ));
                }
                let st = self.lookup_state(&path);
                if st == Some(BindState::Moved) {
                    return Err(self.err(
                        expr.span,
                        "E3006",
                        format!("use of moved value '{}'", Self::root_ident(&path)),
                    ));
                }
                if self.has_any_borrow(&path) {
                    return Err(self.err(
                        expr.span,
                        "E3008",
                        format!("cannot move or assign '{}' while borrowed", path),
                    ));
                }
                if st != Some(BindState::OwnVar) {
                    return Err(self.err(
                        expr.span,
                        "E3007",
                        format!(
                            "mov requires a mutable owned binding ('var'), found '{}'",
                            path
                        ),
                    ));
                }
                self.set_state(&path, BindState::Moved);
            }
            ExprKind::Unary { expr: inner, .. } => self.check_expr(inner)?,
            ExprKind::InRange { value, start, end } => {
                self.check_expr(value)?;
                self.check_expr(start)?;
                self.check_expr(end)?;
            }
            ExprKind::Match { value, arms } => {
                self.check_expr(value)?;
                let base_scopes = self.scopes.clone();
                let base_borrows = self.borrows.clone();
                let base_moved = self.snapshot_moved();
                let mut merged_moved: HashSet<String> = HashSet::new();
                for arm in arms {
                    self.reset_from_snapshot(&base_scopes, &base_borrows);
                    self.push_scope();
                    match &arm.pat {
                        MatchPat::Some(n) | MatchPat::Ok(n) | MatchPat::Err(n) => {
                            self.scopes.last_mut().unwrap().insert(n.clone(), BindState::Shared);
                        }
                        MatchPat::EnumPayload { binding, .. } if binding != "_" => {
                            self.scopes.last_mut().unwrap().insert(binding.clone(), BindState::Shared);
                        }
                        _ => {}
                    }
                    if let Some(g) = &arm.guard {
                        self.check_expr(g)?;
                    }
                    self.check_expr(&arm.value)?;
                    self.pop_scope();
                    merged_moved.extend(self.snapshot_moved());
                }
                self.reset_from_snapshot(&base_scopes, &base_borrows);
                self.restore_moved(&merged_moved, &base_moved);
            }
            ExprKind::Binary { lhs, rhs, .. } | ExprKind::OrElse { lhs, rhs } => {
                self.check_expr(lhs)?;
                self.check_expr(rhs)?;
            }
            ExprKind::Cast { expr: inner, .. } => self.check_expr(inner)?,
            ExprKind::Call { callee, args, .. } => {
                self.check_expr(callee)?;
                for a in args {
                    self.check_expr(a)?;
                }
                if let ExprKind::Field { base, field } = &callee.kind {
                    if matches!(field.as_str(), "push" | "try_push" | "clear" | "pop") {
                        if let Some(path) = Self::extract_path(base) {
                            if self.has_span_borrow(&path) {
                                return Err(self.err(
                                    expr.span,
                                    "E3008",
                                    format!(
                                        "cannot call '{}()' on '{}' while a Span view is active",
                                        field, path
                                    ),
                                ));
                            }
                        }
                    }
                }
                self.check_call_aliasing(callee, args, expr.span)?;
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
            ExprKind::ObjLit { fields, .. } => {
                for f in fields {
                    self.check_expr(&f.value)?;
                }
            }
            ExprKind::ArrayLit(elems) | ExprKind::Tuple(elems) => {
                for e in elems {
                    self.check_expr(e)?;
                }
            }
            ExprKind::Lambda {
                params,
                expr_body,
                block_body,
                ..
            } => {
                self.push_scope();
                for p in params {
                    self.scopes
                        .last_mut()
                        .unwrap()
                        .insert(p.name.clone(), BindState::OwnLet);
                }
                if let Some(e) = expr_body {
                    self.check_expr(e)?;
                }
                if let Some(b) = block_body {
                    self.check_stmts(&b.stmts)?;
                }
                self.pop_scope();
            }
            ExprKind::RawExpr(raw) => self.check_raw_captures(raw)?,
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn check_file(path: &str) -> Result<(), Diagnostic> {
        let src = std::fs::read_to_string(path).unwrap();
        let tokens = Lexer::new(path, &src).tokenize().unwrap();
        let prog = Parser::new(path, &src, tokens).parse_program().unwrap();
        OwnershipChecker::new(path).check_program(&prog)
    }

    #[test]
    fn stage4_fail_fixtures_match_expected_codes() {
        let cases = [
            ("../examples/fail/fail_let_mov.cib", "E3007"),
            ("../examples/fail/fail_mov_expr.cib", "E3007"),
            ("../examples/fail/fail_use_after_move.cib", "E3006"),
            ("../examples/fail/fail_branch_merge.cib", "E3006"),
            ("../examples/fail/fail_loop_merge.cib", "E3006"),
            ("../examples/fail/fail_borrow_assign.cib", "E3008"),
            ("../examples/fail/fail_mut_exclusive.cib", "E3005"),
        ];
        for (path, expected) in cases {
            match check_file(path) {
                Ok(()) => panic!("expected {} for {}, got Ok", expected, path),
                Err(d) => assert_eq!(
                    d.code, expected,
                    "for {}: expected {}, got {} ({})",
                    path, expected, d.code, d.message
                ),
            }
        }
    }

    #[test]
    fn rejects_call_site_mut_aliasing_e3005() {
        let src_dup = r#"
fn swap(mut a: i32, mut b: i32) { let t = a; a = b; b = t; }
fn main() -> i32 {
    var x = 1;
    swap(x, x);
    return 0;
}
"#;
        let t1 = Lexer::new("a.cib", src_dup).tokenize().unwrap();
        let p1 = Parser::new("a.cib", src_dup, t1).parse_program().unwrap();
        assert_eq!(
            OwnershipChecker::new("a.cib").check_program(&p1).unwrap_err().code,
            "E3005"
        );

        let src_overlap = r#"
struct P { x: i32 = 0; y: i32 = 0; }
fn touch(mut a: P, brw b: i32) { a.x = b; }
fn main() -> i32 {
    var p = P { x: 1, y: 2 };
    touch(p, p.y);
    return 0;
}
"#;
        let t2 = Lexer::new("b.cib", src_overlap).tokenize().unwrap();
        let p2 = Parser::new("b.cib", src_overlap, t2).parse_program().unwrap();
        assert_eq!(
            OwnershipChecker::new("b.cib").check_program(&p2).unwrap_err().code,
            "E3005"
        );

        let src_disjoint = r#"
fn swap(mut a: i32, mut b: i32) { let t = a; a = b; b = t; }
struct P { x: i32 = 0; y: i32 = 0; }
fn main() -> i32 {
    var p = P { x: 1, y: 2 };
    swap(p.x, p.y);
    return 0;
}
"#;
        let t3 = Lexer::new("c.cib", src_disjoint).tokenize().unwrap();
        let p3 = Parser::new("c.cib", src_disjoint, t3).parse_program().unwrap();
        assert!(OwnershipChecker::new("c.cib").check_program(&p3).is_ok());
    }

    #[test]
    fn rejects_span_invalidation_e3008() {
        let bad_cases = [
            (
                "push",
                r#"
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    let s = v.as_span();
    v.push(2);
    return s.len() as i32;
}
"#,
            ),
            (
                "try_push",
                r#"
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    let s = v.as_span();
    let _ = v.try_push(2);
    return s.len() as i32;
}
"#,
            ),
            (
                "clear",
                r#"
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    let s = v.as_span();
    v.clear();
    return s.len() as i32;
}
"#,
            ),
            (
                "pop",
                r#"
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    let s = v.as_span();
    let _ = v.pop();
    return s.len() as i32;
}
"#,
            ),
            (
                "mov",
                r#"
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    let s = v.as_span();
    let v2 = mov v;
    return (s.len() + v2.len()) as i32;
}
"#,
            ),
            (
                "slice_push",
                r#"
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    v.push(2);
    let full = v.as_span();
    let sub = full.slice(0, 1);
    v.push(3);
    return sub.len() as i32;
}
"#,
            ),
        ];
        for (name, src) in bad_cases {
            let t = Lexer::new("span.cib", src).tokenize().unwrap();
            let p = Parser::new("span.cib", src, t).parse_program().unwrap();
            let err = OwnershipChecker::new("span.cib")
                .check_program(&p)
                .expect_err(&format!("expected E3008 for {}", name));
            assert_eq!(err.code, "E3008", "case {}: {}", name, err.message);
        }

        let ok_after_scope = r#"
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    {
        let s = v.as_span();
        if s.len() != 1 { return 1; }
    }
    v.push(2);
    v.clear();
    return 0;
}
"#;
        let t = Lexer::new("ok.cib", ok_after_scope).tokenize().unwrap();
        let p = Parser::new("ok.cib", ok_after_scope, t).parse_program().unwrap();
        assert!(OwnershipChecker::new("ok.cib").check_program(&p).is_ok());
    }

    #[test]
    fn rejects_span_escape_lifetime_e3008() {
        let bad_cases = [
            (
                "struct_field_direct",
                r#"
struct Holder {
    buf: Span<i32>;
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "struct_field_nested_optional",
                r#"
struct Holder {
    buf: Span<f32>?;
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "struct_field_array",
                r#"
struct Holder {
    bufs: [2]Span<i32>;
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "return_local_vec_span",
                r#"
fn dangle() -> Span<i32> {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    let s = v.as_span();
    return s;
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "return_local_array_as_span",
                r#"
fn dangle() -> Span<f32> {
    var arr: [4]f32 = [1.0, 2.0, 3.0, 4.0];
    return arr.as_span();
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "return_local_slice",
                r#"
fn dangle() -> Span<i32> {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    v.push(2);
    let full = v.as_span();
    let sub = full.slice(0, 1);
    return sub;
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "return_owned_param_span",
                r#"
fn dangle(v: Vec<i32>) -> Span<i32> {
    return v.as_span();
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "escape_inner_scope_to_outer_var",
                r#"
fn main() -> i32 {
    var init: [2]i32 = [1, 2];
    var outer = init.as_span();
    {
        var inner: [2]i32 = [3, 4];
        outer = inner.as_span();
    }
    return outer.len() as i32;
}
"#,
            ),
        ];
        for (name, src) in bad_cases {
            let t = Lexer::new("escape.cib", src).tokenize().unwrap();
            let p = Parser::new("escape.cib", src, t).parse_program().unwrap();
            let err = OwnershipChecker::new("escape.cib")
                .check_program(&p)
                .expect_err(&format!("expected E3008 for {}", name));
            assert_eq!(err.code, "E3008", "case {}: {}", name, err.message);
        }

        let ok_cases = [
            (
                "return_span_param_slice",
                r#"
fn first_half(s: Span<i32>) -> Span<i32> {
    return s.slice(0, 1);
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "return_borrowed_vec_span",
                r#"
fn view_vec(brw v: Vec<i32>) -> Span<i32> {
    return v.as_span();
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "reassign_same_scope_span",
                r#"
fn main() -> i32 {
    var a: [2]i32 = [1, 2];
    var b: [2]i32 = [3, 4];
    var sp = a.as_span();
    sp = b.as_span();
    return sp.len() as i32;
}
"#,
            ),
        ];
        for (name, src) in ok_cases {
            let t = Lexer::new("ok.cib", src).tokenize().unwrap();
            let p = Parser::new("ok.cib", src, t).parse_program().unwrap();
            OwnershipChecker::new("ok.cib")
                .check_program(&p)
                .unwrap_or_else(|d| panic!("case {} failed unexpectedly: {}", name, d));
        }
    }

    #[test]
    fn rejects_enum_span_and_interproc_borrow_chain_e3008() {
        let bad_cases = [
            (
                "enum_payload_span",
                r#"
enum Msg {
    Samples(Span<f32>),
    Empty,
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "enum_payload_optional_span",
                r#"
enum Msg {
    MaybeSamples(Span<i32>?),
    None,
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "interproc_get_view_push",
                r#"
fn get_view(brw v: Vec<i32>) -> Span<i32> {
    return v.as_span();
}
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    let s = get_view(v);
    v.push(2);
    return s.len() as i32;
}
"#,
            ),
            (
                "interproc_chained_return_local",
                r#"
fn inner_view(brw v: Vec<i32>) -> Span<i32> {
    return v.as_span();
}
fn outer_view(brw v: Vec<i32>) -> Span<i32> {
    return inner_view(v);
}
fn bad() -> Span<i32> {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    return outer_view(v);
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "interproc_span_identity_push",
                r#"
fn id_span(s: Span<i32>) -> Span<i32> {
    return s;
}
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    let s1 = v.as_span();
    let s2 = id_span(s1);
    v.push(2);
    return s2.len() as i32;
}
"#,
            ),
            (
                "interproc_multi_borrow_push_second",
                r#"
fn pick(brw a: Vec<i32>, brw b: Vec<i32>, flag: bool) -> Span<i32> {
    if flag { return a.as_span(); }
    return b.as_span();
}
fn main() -> i32 {
    var v1: Vec<i32> = Vec.new();
    var v2: Vec<i32> = Vec.new();
    v1.push(1);
    v2.push(2);
    let s = pick(v1, v2, false);
    v2.push(3);
    return s.len() as i32;
}
"#,
            ),
        ];
        for (name, src) in bad_cases {
            let t = Lexer::new("chain.cib", src).tokenize().unwrap();
            let p = Parser::new("chain.cib", src, t).parse_program().unwrap();
            let err = OwnershipChecker::new("chain.cib")
                .check_program(&p)
                .expect_err(&format!("expected E3008 for {}", name));
            assert_eq!(err.code, "E3008", "case {}: {}", name, err.message);
        }

        let ok_chain = r#"
fn inner_view(brw v: Vec<i32>) -> Span<i32> {
    return v.as_span();
}
fn outer_view(brw v: Vec<i32>) -> Span<i32> {
    return inner_view(v);
}
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    v.push(1);
    {
        let s = outer_view(v);
        if s.len() != 1 { return 1; }
    }
    v.push(2);
    return 0;
}
"#;
        let t = Lexer::new("ok_chain.cib", ok_chain).tokenize().unwrap();
        let p = Parser::new("ok_chain.cib", ok_chain, t).parse_program().unwrap();
        OwnershipChecker::new("ok_chain.cib")
            .check_program(&p)
            .unwrap_or_else(|d| panic!("ok_chain failed: {}", d));
    }

    #[test]
    fn stage4_pass_fixtures_ownership_ok() {
        for path in [
            "../examples/pass/pass_basic.cib",
            "../examples/pass/pass_mov.cib",
            "../examples/pass/pass_borrow.cib",
            "../examples/pass/pass_loop.cib",
            "../examples/pass/pass_moveonly.cib",
            "../examples/pass/pass_optional.cib",
            "../examples/pass/pass_result.cib",
        ] {
            check_file(path).unwrap_or_else(|d| panic!("{} failed: {}", path, d));
        }
    }

    #[test]
    fn rejects_destroy_move_and_self_reassign() {
        let cases = [
            (
                "mov_field",
                "E3007",
                r#"
struct Inner { x: i32 = 0; }
struct Outer {
    inner: Inner;
    destroy {
        let _ = mov self.inner;
    }
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "mov_self",
                "E3007",
                r#"
struct S {
    x: i32 = 0;
    destroy {
        let _ = mov self;
    }
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "mov_field_in_branch",
                "E3007",
                r#"
struct Inner { x: i32 = 0; }
struct Outer {
    flag: bool = false;
    inner: Inner;
    destroy {
        if self.flag {
            let _ = mov self.inner;
        }
    }
}
fn main() -> i32 { return 0; }
"#,
            ),
            (
                "reassign_self",
                "E3002",
                r#"
struct S {
    x: i32 = 0;
    destroy {
        self = S { x: 1 };
    }
}
fn main() -> i32 { return 0; }
"#,
            ),
        ];
        for (name, expected, src) in cases {
            let t = Lexer::new(name, src).tokenize().unwrap();
            let p = Parser::new(name, src, t).parse_program().unwrap();
            let err = OwnershipChecker::new(name)
                .check_program(&p)
                .expect_err(&format!("expected {} for {}", expected, name));
            assert_eq!(err.code, expected, "case {}: {}", name, err.message);
        }

        // @raw(mov self) is already rejected earlier at parse time (E1002)
        let raw_self = r#"
struct S {
    x: i32 = 0;
    destroy {
        @raw(mov self) { }
    }
}
fn main() -> i32 { return 0; }
"#;
        let t = Lexer::new("raw_mov_self", raw_self).tokenize().unwrap();
        let err = Parser::new("raw_mov_self", raw_self, t)
            .parse_program()
            .expect_err("expected E1002 for @raw(mov self)");
        assert_eq!(err.code, "E1002", "{}", err.message);
    }

    #[test]
    fn rejects_impl_method_and_imported_span_invalidation_e3008() {
        let impl_bad = r#"
struct Buf {
    data: Vec<i32>;
}
impl Buf {
    fn view(self) -> Span<i32> {
        return self.data.as_span();
    }
    fn pick_arg(self, brw other: Vec<i32>) -> Span<i32> {
        return other.as_span();
    }
}
fn main() -> i32 {
    var b = Buf { data: Vec.new() };
    let s = b.view();
    b.data.push(1);
    return s.len() as i32;
}
"#;
        let t = Lexer::new("impl_bad.cib", impl_bad).tokenize().unwrap();
        let p = Parser::new("impl_bad.cib", impl_bad, t).parse_program().unwrap();
        let err = OwnershipChecker::new("impl_bad.cib")
            .check_program(&p)
            .expect_err("expected E3008 for impl method span invalidation");
        assert_eq!(err.code, "E3008", "{}", err.message);

        let impl_arg_bad = r#"
struct Helper { tag: i32 = 0; }
impl Helper {
    fn pick_arg(self, brw other: Vec<i32>) -> Span<i32> {
        return other.as_span();
    }
}
fn main() -> i32 {
    let h = Helper {};
    var v: Vec<i32> = Vec.new();
    let s = h.pick_arg(v);
    v.push(1);
    return s.len() as i32;
}
"#;
        let t = Lexer::new("impl_arg_bad.cib", impl_arg_bad).tokenize().unwrap();
        let p = Parser::new("impl_arg_bad.cib", impl_arg_bad, t).parse_program().unwrap();
        let err = OwnershipChecker::new("impl_arg_bad.cib")
            .check_program(&p)
            .expect_err("expected E3008 for impl arg span invalidation");
        assert_eq!(err.code, "E3008", "{}", err.message);

        let impl_ok = r#"
struct Buf {
    data: Vec<i32>;
}
impl Buf {
    fn view(self) -> Span<i32> {
        return self.data.as_span();
    }
}
fn main() -> i32 {
    var b = Buf { data: Vec.new() };
    b.data.push(1);
    {
        let s = b.view();
        if s.len() != 1 { return 1; }
    }
    b.data.push(2);
    return 0;
}
"#;
        let t = Lexer::new("impl_ok.cib", impl_ok).tokenize().unwrap();
        let p = Parser::new("impl_ok.cib", impl_ok, t).parse_program().unwrap();
        OwnershipChecker::new("impl_ok.cib")
            .check_program(&p)
            .unwrap_or_else(|d| panic!("impl_ok failed: {}", d));

        // Cross-module qualified function call with imported span metadata
        let mod_bad = r#"
fn main() -> i32 {
    var v: Vec<i32> = Vec.new();
    let s = helper.ext_view(v);
    v.push(1);
    return s.len() as i32;
}
"#;
        let t = Lexer::new("mod_bad.cib", mod_bad).tokenize().unwrap();
        let p = Parser::new("mod_bad.cib", mod_bad, t).parse_program().unwrap();
        let mut oc = OwnershipChecker::new("mod_bad.cib");
        let mut imp_fns = HashMap::new();
        imp_fns.insert("helper.ext_view".to_string(), vec![0]);
        oc.set_imported_span_ret_params(imp_fns, HashMap::new());
        let err = oc
            .check_program(&p)
            .expect_err("expected E3008 for cross-module span invalidation");
        assert_eq!(err.code, "E3008", "{}", err.message);
    }
}
