use crate::ast::*;

use super::Codegen;

impl Codegen {

    pub(super) fn default_value_for(&self, tr: &TypeRef) -> String {
        if tr.optional {
            return format!("{}()", self.emit_type(tr));
        }
        match &tr.kind {
            TypeKind::Array { .. } | TypeKind::Tuple(_) => "{}".into(),
            TypeKind::Named { name, .. } => match name.as_str() {
                "bool" => "false".into(),
                "char" => "'\\0'".into(),
                "f32" => "0.0f".into(),
                "f64" => "0.0".into(),
                "str" => "\"\"".into(),
                "rawptr" => "nullptr".into(),
                other if self.extern_types.contains(other) => "nullptr".into(),
                "i64" => "0LL".into(),
                "u64" => "0ULL".into(),
                "i8" | "i16" | "i32" | "isize" | "u8" | "u16" | "u32" | "usize" => "0".into(),
                _ => format!("{}()", self.emit_type(tr)),
            },
        }
    }

    pub(super) fn is_result_ref(tr: &TypeRef) -> bool {
        matches!(&tr.kind, TypeKind::Named { name, .. } if name == "Result") && !tr.optional
    }


    pub(super) fn is_primitive_param(&self, tr: &TypeRef) -> bool {
        if tr.optional {
            return false;
        }
        match &tr.kind {
            TypeKind::Array { .. } | TypeKind::Tuple(_) => false,
            TypeKind::Named { name, .. } => {
                matches!(
                    name.as_str(),
                    "i8" | "i16"
                        | "i32"
                        | "i64"
                        | "isize"
                        | "u8"
                        | "u16"
                        | "u32"
                        | "u64"
                        | "usize"
                        | "f32"
                        | "f64"
                        | "bool"
                        | "char"
                        | "str"
                        | "rawptr"
                        | "void"
                ) || self.enums.contains(name) || self.extern_types.contains(name)
            }
        }
    }


    pub(super) fn emit_type(&self, tr: &TypeRef) -> String {
        let base = match &tr.kind {
            TypeKind::Array { elem, len } => {
                format!("Array<{}, {}>", self.emit_type(elem), len)
            }
            TypeKind::Tuple(elems) => {
                let parts: Vec<String> = elems.iter().map(|t| self.emit_type(t)).collect();
                if elems.len() == 2 {
                    format!("CB_Tuple2<{}, {}>", parts[0], parts[1])
                } else {
                    format!("CB_Tuple3<{}, {}, {}>", parts[0], parts[1], parts[2])
                }
            }
            TypeKind::Named { name, args } => match name.as_str() {
                "i8" => "signed char".into(),
                "i16" => "short".into(),
                "i32" => "int".into(),
                "i64" => "int64_t".into(),
                "isize" => "intptr_t".into(),
                "u8" => "unsigned char".into(),
                "u16" => "unsigned short".into(),
                "u32" => "unsigned int".into(),
                "u64" => "uint64_t".into(),
                "usize" => "uintptr_t".into(),
                "f32" => "float".into(),
                "f64" => "double".into(),
                "bool" => "bool".into(),
                "char" => "char".into(),
                "str" => "const char*".into(),
                "rawptr" => "void*".into(),
                other if self.extern_types.contains(other) => format!("::{}*", other),
                "void" => "void".into(),
                "Result" => {
                    let a: Vec<String> = args.iter().map(|t| self.emit_type(t)).collect();
                    format!("Result<{}>", a.join(", "))
                }
                other => {
                    let esc = Self::escape_ident(other);
                    if args.is_empty() {
                        esc
                    } else {
                        let a: Vec<String> = args.iter().map(|t| self.emit_type(t)).collect();
                        format!("{}<{}>", esc, a.join(", "))
                    }
                }
            },
        };
        if tr.optional {
            format!("Optional<{}>", base)
        } else {
            base
        }
    }


    pub(super) fn infer_cpp_type(&self, expr: &Expr) -> (String, Option<TypeRef>) {
        let sp = expr.span;
        if expr.id != 0 {
            if let Some(tr) = self.expr_types.get(&expr.id) {
                return (self.emit_type(tr), Some(tr.clone()));
            }
        }
        let prim = |name: &str| {
            let tr = TypeRef {
                kind: TypeKind::Named {
                    name: name.into(),
                    args: vec![],
                },
                optional: false,
                span: sp,
            };
            (self.emit_type(&tr), Some(tr))
        };
        match &expr.kind {
            ExprKind::Int(_) => prim("i32"),
            ExprKind::Float(_) => prim("f64"),
            ExprKind::Char(_) => prim("char"),
            ExprKind::Str(_) => prim("str"),
            ExprKind::FStr(_) => {
                let tr = TypeRef {
                    kind: TypeKind::Named { name: "String".into(), args: vec![] },
                    optional: false,
                    span: sp,
                };
                ("String".into(), Some(tr))
            }
            ExprKind::Bool(_) => prim("bool"),
            ExprKind::Nil => ("void*".into(), None),
            ExprKind::Ident(n) => {
                if n == "self" {
                    if let Some(sname) = &self.current_struct {
                        let tr = TypeRef {
                            kind: TypeKind::Named {
                                name: sname.clone(),
                                args: vec![],
                            },
                            optional: false,
                            span: Span::new(1, 1),
                        };
                        return (Self::escape_ident(sname), Some(tr));
                    }
                }
                if let Some(l) = self.lookup_local(n) {
                    return (l.cpp_ty.clone(), l.ty_ref.clone());
                }
                if let Some(ct) = self.consts.get(n) {
                    return (self.emit_type(ct), Some(ct.clone()));
                }
                ("int".into(), None)
            }
            ExprKind::InRange { .. } => prim("bool"),
            ExprKind::Match { arms, .. } => {
                if let Some(first) = arms.first() {
                    self.infer_cpp_type(&first.value)
                } else {
                    ("void".into(), None)
                }
            }
            ExprKind::DotEnum(_) => ("int".into(), None),
            ExprKind::Lambda {
                ret_ty, expr_body, ..
            } => {
                let r = ret_ty.clone().or_else(|| {
                    expr_body.as_ref().and_then(|e| self.infer_cpp_type(e).1)
                });
                ("auto".into(), r)
            }
            ExprKind::Tuple(elems) => {
                let mut refs = Vec::new();
                for el in elems {
                    let (_, r) = self.infer_cpp_type(el);
                    refs.push(r.unwrap_or(TypeRef {
                        kind: TypeKind::Named {
                            name: "i32".into(),
                            args: vec![],
                        },
                        optional: false,
                        span: el.span,
                    }));
                }
                let tr = TypeRef {
                    kind: TypeKind::Tuple(refs),
                    optional: false,
                    span: expr.span,
                };
                (self.emit_type(&tr), Some(tr))
            }
            ExprKind::OrElse { lhs, .. } => {
                let (_, lref) = self.infer_cpp_type(lhs);
                if let Some(tr) = lref {
                    if tr.optional {
                        let mut inner = tr;
                        inner.optional = false;
                        return (self.emit_type(&inner), Some(inner));
                    }
                    if let TypeKind::Named { name, args } = &tr.kind {
                        if name == "Result" {
                            if let Some(ok) = args.first() {
                                return (self.emit_type(ok), Some(ok.clone()));
                            }
                        }
                    }
                }
                ("int".into(), None)
            }
            ExprKind::Cast { ty, .. } => (self.emit_type(ty), Some(ty.clone())),
            ExprKind::ObjLit {
                name, type_args, ..
            } => {
                let tr = TypeRef {
                    kind: TypeKind::Named {
                        name: name.clone(),
                        args: type_args.clone(),
                    },
                    optional: false,
                    span: sp,
                };
                (self.emit_type(&tr), Some(tr))
            }
            ExprKind::Unary {
                op: UnOp::Mov,
                expr: inner,
            } => self.infer_cpp_type(inner),
            ExprKind::Unary {
                op: UnOp::Some,
                expr: inner,
            } => {
                let (_, iref) = self.infer_cpp_type(inner);
                if let Some(mut t) = iref {
                    t.optional = true;
                    return (self.emit_type(&t), Some(t));
                }
                ("Optional<int>".into(), None)
            }
            ExprKind::Binary { op, lhs, .. } => {
                if op.is_comparison() || matches!(op, BinOp::And | BinOp::Or) {
                    prim("bool")
                } else {
                    self.infer_cpp_type(lhs)
                }
            }
            ExprKind::Call { callee, .. } => {
                if let ExprKind::Ident(name) = &callee.kind {
                    if let Some(r) = self.fn_rets.get(name) {
                        return (self.emit_type(r), Some(r.clone()));
                    }
                }
                if let ExprKind::Field { base, field } = &callee.kind {
                    if let ExprKind::Ident(ename) = &base.kind {
                        if self.enums.contains(ename) {
                            let tr = TypeRef {
                                kind: TypeKind::Named {
                                    name: ename.clone(),
                                    args: vec![],
                                },
                                optional: false,
                                span: Span::new(1, 1),
                            };
                            return (Self::escape_ident(ename), Some(tr));
                        }
                    }
                    if let ExprKind::Ident(mod_name) = &base.kind {
                        if let Some(r) = self.fn_rets.get(&format!("{}.{}", mod_name, field)) {
                            return (self.emit_type(r), Some(r.clone()));
                        }
                    }
                    let (bcpp, _) = self.infer_cpp_type(base);
                    let clean_b = bcpp.trim_end_matches('&').trim().to_string();
                    if let Some(r) = self.method_rets.get(&(clean_b, field.clone())) {
                        return (self.emit_type(r), Some(r.clone()));
                    }
                    if matches!(&base.kind, ExprKind::Ident(n) if n == "String") {
                        if field == "from" {
                            let tr = TypeRef {
                                kind: TypeKind::Named { name: "String".into(), args: vec![] },
                                optional: false,
                                span: sp,
                            };
                            return ("String".into(), Some(tr));
                        }
                        if field == "try_from" {
                            let tr = TypeRef {
                                kind: TypeKind::Named {
                                    name: "Result".into(),
                                    args: vec![
                                        TypeRef { kind: TypeKind::Named { name: "String".into(), args: vec![] }, optional: false, span: sp },
                                        TypeRef { kind: TypeKind::Named { name: "AllocErr".into(), args: vec![] }, optional: false, span: sp },
                                    ],
                                },
                                optional: false,
                                span: sp,
                            };
                            return ("Result<String, AllocErr>".into(), Some(tr));
                        }
                    }
                    let bty = self.infer_cpp_type(base).0;
                    if bty == "const char*" && field == "len" {
                        return prim("usize");
                    }
                    if bty == "String" {
                        match field.as_str() {
                            "as_str" => return prim("str"),
                            "len" | "cap" => return prim("usize"),
                            "is_empty" => return prim("bool"),
                            "try_push_str" => {
                                let tr = TypeRef {
                                    kind: TypeKind::Named {
                                        name: "Result".into(),
                                        args: vec![
                                            TypeRef { kind: TypeKind::Named { name: "bool".into(), args: vec![] }, optional: false, span: sp },
                                            TypeRef { kind: TypeKind::Named { name: "AllocErr".into(), args: vec![] }, optional: false, span: sp },
                                        ],
                                    },
                                    optional: false,
                                    span: sp,
                                };
                                return ("Result<bool, AllocErr>".into(), Some(tr));
                            }
                            _ => return ("void".into(), None),
                        }
                    }
                    let bref = self.infer_cpp_type(base).1;
                    if let Some(TypeRef {
                        kind: TypeKind::Array { elem, .. },
                        ..
                    }) = &bref
                    {
                        if field == "as_span" {
                            let tr = TypeRef {
                                kind: TypeKind::Named {
                                    name: "Span".into(),
                                    args: vec![(**elem).clone()],
                                },
                                optional: false,
                                span: sp,
                            };
                            return (self.emit_type(&tr), Some(tr));
                        }
                        if field == "len" {
                            return prim("usize");
                        }
                    }
                    if let Some(TypeRef {
                        kind: TypeKind::Named { name, args },
                        ..
                    }) = bref
                    {
                        if name == "Vec" {
                            let elem = args.first().cloned();
                            match field.as_str() {
                                "len" | "cap" => return prim("usize"),
                                "is_empty" => return prim("bool"),
                                "as_span" => {
                                    if let Some(e) = elem {
                                        let tr = TypeRef {
                                            kind: TypeKind::Named {
                                                name: "Span".into(),
                                                args: vec![e],
                                            },
                                            optional: false,
                                            span: sp,
                                        };
                                        return (self.emit_type(&tr), Some(tr));
                                    }
                                    return ("Span<int>".into(), None);
                                }
                                "pop" => {
                                    if let Some(mut e) = elem {
                                        e.optional = true;
                                        return (self.emit_type(&e), Some(e));
                                    }
                                    return ("Optional<int>".into(), None);
                                }
                                "try_push" => {
                                    let tr = TypeRef {
                                        kind: TypeKind::Named {
                                            name: "Result".into(),
                                            args: vec![
                                                TypeRef { kind: TypeKind::Named { name: "bool".into(), args: vec![] }, optional: false, span: sp },
                                                TypeRef { kind: TypeKind::Named { name: "AllocErr".into(), args: vec![] }, optional: false, span: sp },
                                            ],
                                        },
                                        optional: false,
                                        span: sp,
                                    };
                                    return ("Result<bool, AllocErr>".into(), Some(tr));
                                }
                                _ => return ("void".into(), None),
                            }
                        }
                        if name == "Box" {
                            if field == "get" {
                                if let Some(el) = args.first() {
                                    return (self.emit_type(el), Some(el.clone()));
                                }
                            }
                            return ("void".into(), None);
                        }
                        if name == "HashMap" {
                            match field.as_str() {
                                "len" | "cap" => return prim("usize"),
                                "is_empty" | "contains" | "remove" => return prim("bool"),
                                "get" => {
                                    if let Some(vt) = args.get(1) {
                                        let mut tr = vt.clone();
                                        tr.optional = true;
                                        return (self.emit_type(&tr), Some(tr));
                                    }
                                    return ("Optional<int>".into(), None);
                                }
                                _ => return ("void".into(), None),
                            }
                        }
                        if name == "Span" {
                            let elem = args.first().cloned();
                            match field.as_str() {
                                "len" => return prim("usize"),
                                "is_empty" => return prim("bool"),
                                "slice" => {
                                    if let Some(e) = elem {
                                        let tr = TypeRef {
                                            kind: TypeKind::Named {
                                                name: "Span".into(),
                                                args: vec![e],
                                            },
                                            optional: false,
                                            span: sp,
                                        };
                                        return (self.emit_type(&tr), Some(tr));
                                    }
                                    return ("Span<int>".into(), None);
                                }
                                _ => return ("void".into(), None),
                            }
                        }
                    }
                }
                ("int".into(), None)
            }
            ExprKind::Field { base, field } => {
                let (_, bref) = self.infer_cpp_type(base);
                if let Some(TypeRef {
                    kind: TypeKind::Named { name, .. },
                    ..
                }) = bref
                {
                    if let Some(fty) = self.find_field_ref(&name, field) {
                        return (self.emit_type(&fty), Some(fty));
                    }
                }
                ("int".into(), None)
            }
            ExprKind::Index { base, .. } => {
                let (_, bref) = self.infer_cpp_type(base);
                if let Some(tr) = bref {
                    match tr.kind {
                        TypeKind::Array { elem, .. } => {
                            return (self.emit_type(&elem), Some(*elem));
                        }
                        TypeKind::Named { name, .. } if name == "str" => {
                            return (
                                "uint8_t".into(),
                                Some(TypeRef {
                                    kind: TypeKind::Named {
                                        name: "u8".into(),
                                        args: vec![],
                                    },
                                    optional: false,
                                    span: tr.span,
                                }),
                            );
                        }
                        TypeKind::Named { name, args } if name == "Vec" || name == "Span" => {
                            if let Some(elem) = args.into_iter().next() {
                                return (self.emit_type(&elem), Some(elem));
                            }
                        }
                        _ => {}
                    }
                }
                ("int".into(), None)
            }
            ExprKind::RawExpr(raw) => {
                if let Some(r) = &raw.ret_ty {
                    (self.emit_type(r), Some(r.clone()))
                } else {
                    ("void".into(), None)
                }
            }
            _ => ("int".into(), None),
        }
    }

    pub(super) fn find_field_ref(&self, struct_name: &str, field: &str) -> Option<TypeRef> {
        let (pf, of) = self.all_fields(struct_name);
        for f in pf.into_iter().chain(of.into_iter()) {
            if f.name == field {
                return Some(f.ty);
            }
        }
        None
    }

}
