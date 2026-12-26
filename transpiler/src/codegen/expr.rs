use std::collections::HashMap;

use crate::ast::*;

use super::{Codegen, LocalInfo};

impl Codegen {

    pub(super) fn emit_raw_lambda(&self, raw: &RawBlock) -> String {
        let mut params = Vec::new();
        let mut args = Vec::new();
        for cap in &raw.captures {
            let nm = Self::escape_ident(&cap.name);
            let ty = self
                .lookup_local(&cap.name)
                .map(|l| l.cpp_ty.clone())
                .unwrap_or_else(|| "int".into());
            match cap.mode {
                RawCapMode::Val => {
                    params.push(format!("{} {}", ty, nm));
                    args.push(nm);
                }
                RawCapMode::Mov => {
                    params.push(format!("{} {}", ty, nm));
                    args.push(format!("static_cast<{}&&>({})", ty, nm));
                }
                RawCapMode::Mut | RawCapMode::Out => {
                    params.push(format!("{}& {}", ty, nm));
                    args.push(nm);
                }
                RawCapMode::Brw => {
                    params.push(format!("const {}& {}", ty, nm));
                    args.push(nm);
                }
            }
        }
        let ret = match &raw.ret_ty {
            Some(r) => format!(" -> {}", self.emit_type(r)),
            None => String::new(),
        };
        format!(
            "[]({}){} {}({})",
            params.join(", "),
            ret,
            raw.body,
            args.join(", ")
        )
    }


    pub(super) fn escape_printf_text(s: &str) -> String {
        let mut out = String::new();
        for c in s.chars() {
            match c {
                '%' => out.push_str("%%"),
                '\n' => out.push_str("\\n"),
                '\t' => out.push_str("\\t"),
                '\r' => out.push_str("\\r"),
                '\0' => out.push_str("\\0"),
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                other => out.push(other),
            }
        }
        out
    }

    pub(super) fn build_printf_fmt(&mut self, parts: &[InterpPart], newline: bool) -> (String, Vec<String>) {
        let mut fmt = String::new();
        let mut args = Vec::new();
        for p in parts {
            match p {
                InterpPart::Text(t) => fmt.push_str(&Self::escape_printf_text(t)),
                InterpPart::Expr(e) => {
                    let (cpp_ty, tref) = self.infer_cpp_type(e);
                    let es = self.emit_expr(e, None);
                    match cpp_ty.as_str() {
                        "bool" => {
                            fmt.push_str("%s");
                            args.push(format!("(({}) ? \"true\" : \"false\")", es));
                        }
                        "char" => {
                            fmt.push_str("%c");
                            args.push(es);
                        }
                        "const char*" => {
                            fmt.push_str("%s");
                            args.push(es);
                        }
                        "String" => {
                            fmt.push_str("%s");
                            args.push(format!("{}.as_str()", es));
                        }
                        "float" | "double" => {
                            fmt.push_str("%g");
                            args.push(es);
                        }
                        "int64_t" | "intptr_t" | "long" => {
                            fmt.push_str("%lld");
                            args.push(format!("static_cast<long long>({})", es));
                        }
                        "uint64_t" | "uintptr_t" | "unsigned long" => {
                            fmt.push_str("%llu");
                            args.push(format!("static_cast<unsigned long long>({})", es));
                        }
                        "unsigned int" | "unsigned short" | "unsigned char" => {
                            fmt.push_str("%u");
                            args.push(es);
                        }
                        _ => {
                            if matches!(
                                tref.as_ref().map(|t| &t.kind),
                                Some(TypeKind::Named { name, .. }) if name == "usize" || name == "u64"
                            ) {
                                fmt.push_str("%lu");
                            } else {
                                fmt.push_str("%d");
                            }
                            args.push(es);
                        }
                    }
                }
            }
        }
        if newline {
            fmt.push_str("\\n");
        }
        (fmt, args)
    }


    pub(super) fn emit_cond(&mut self, expr: &Expr) -> String {
        let s = self.emit_expr(expr, None);
        if matches!(
            expr.kind,
            ExprKind::Binary { .. } | ExprKind::Unary { op: UnOp::Not, .. } | ExprKind::InRange { .. }
        ) {
            if let Some(inner) = s.strip_prefix('(').and_then(|t| t.strip_suffix(')')) {
                return inner.to_string();
            }
        }
        s
    }

    pub(super) fn emit_match_pat_simple(
        &self,
        pat: &MatchPat,
        vref: Option<&TypeRef>,
    ) -> Option<String> {
        match pat {
            MatchPat::Wildcard => None,
            MatchPat::Nil => Some("!_cb_m.has".into()),
            MatchPat::DotEnum(variant) => {
                let raw_ename = match vref.map(|t| &t.kind) {
                    Some(TypeKind::Named { name, .. }) => name.clone(),
                    _ => String::new(),
                };
                let ename = Self::escape_ident(&raw_ename);
                let vesc = Self::escape_ident(variant);
                if self.payload_enums.contains(&raw_ename) {
                    Some(format!("_cb_m._tag == {}::Tag::{}", ename, vesc))
                } else {
                    Some(format!("_cb_m == {}::{}", ename, vesc))
                }
            }
            MatchPat::QualEnum { enum_name, variant } => {
                let ename = Self::escape_ident(enum_name);
                let vesc = Self::escape_ident(variant);
                if self.payload_enums.contains(enum_name) {
                    Some(format!("_cb_m._tag == {}::Tag::{}", ename, vesc))
                } else {
                    Some(format!("_cb_m == {}::{}", ename, vesc))
                }
            }
            MatchPat::Int(n) => Some(format!("_cb_m == {}", n)),
            MatchPat::Bool(b) => Some(format!("_cb_m == {}", if *b { "true" } else { "false" })),
            MatchPat::Char(c) => Some(format!("_cb_m == '{}'", c)),
            MatchPat::Or(pats) => {
                let conds: Vec<String> = pats
                    .iter()
                    .filter_map(|p| self.emit_match_pat_simple(p, vref))
                    .collect();
                if conds.is_empty() {
                    None
                } else {
                    Some(format!("({})", conds.join(" || ")))
                }
            }
            _ => None,
        }
    }

    pub(super) fn emit_expr(&mut self, expr: &Expr, expected: Option<&TypeRef>) -> String {
        match &expr.kind {
            ExprKind::Int(v) => {
                if let Some(TypeRef {
                    kind: TypeKind::Named { name, .. },
                    ..
                }) = expected
                {
                    match name.as_str() {
                        "i64" | "isize" => return format!("{}LL", v),
                        "u64" | "usize" => return format!("{}ULL", v),
                        _ => {}
                    }
                }
                if *v > i64::MAX as i128 {
                    return format!("{}ULL", v);
                }
                format!("{}", v)
            }
            ExprKind::Float(f) => {
                let s = if f.fract() == 0.0 {
                    format!("{:.1}", f)
                } else {
                    format!("{}", f)
                };
                if matches!(
                    expected.map(|t| &t.kind),
                    Some(TypeKind::Named { name, .. }) if name == "f32"
                ) {
                    format!("{}f", s)
                } else {
                    s
                }
            }
            ExprKind::Char(c) => match c {
                '\n' => "'\\n'".into(),
                '\t' => "'\\t'".into(),
                '\r' => "'\\r'".into(),
                '\0' => "'\\0'".into(),
                '\\' => "'\\\\'".into(),
                '\'' => "'\\''".into(),
                other => format!("'{}'", other),
            },
            ExprKind::Str(s) => {
                let mut esc = String::new();
                for c in s.chars() {
                    match c {
                        '\n' => esc.push_str("\\n"),
                        '\t' => esc.push_str("\\t"),
                        '\r' => esc.push_str("\\r"),
                        '\0' => esc.push_str("\\0"),
                        '\\' => esc.push_str("\\\\"),
                        '"' => esc.push_str("\\\""),
                        other => esc.push(other),
                    }
                }
                format!("\"{}\"", esc)
            }
            ExprKind::FStr(parts) => {
                let (fmt, args) = self.build_printf_fmt(parts, false);
                let arg_tail = if args.is_empty() {
                    String::new()
                } else {
                    format!(", {}", args.join(", "))
                };
                format!(
                    "[&]() -> String {{ int _cb_n = snprintf(nullptr, 0, \"{}\"{}); String _cb_s; if (_cb_n > 0) {{ if (!_cb_s.reserve_extra(static_cast<unsigned long>(_cb_n))) {{ cb_oom(static_cast<unsigned long>(_cb_n) + 1UL); }} snprintf(_cb_s.ptr, static_cast<unsigned long>(_cb_n) + 1UL, \"{}\"{}); _cb_s.len_val = static_cast<unsigned long>(_cb_n); }} return _cb_s; }}()",
                    fmt, arg_tail, fmt, arg_tail
                )
            }
            ExprKind::Bool(b) => if *b { "true" } else { "false" }.into(),
            ExprKind::Nil => {
                if let Some(exp) = expected {
                    if exp.optional {
                        return format!("{}()", self.emit_type(exp));
                    }
                }
                "nullptr".into()
            }
            ExprKind::Ident(name) => {
                if name == "self" {
                    "(*this)".into()
                } else {
                    Self::escape_ident(name)
                }
            }
            ExprKind::Unary { op, expr: inner } => match op {
                UnOp::Not => format!("(!{})", self.emit_expr(inner, None)),
                UnOp::Neg => format!("(-{})", self.emit_expr(inner, expected)),
                UnOp::Mov => {
                    let (ty, _) = self.infer_cpp_type(inner);
                    format!("static_cast<{}&&>({})", ty, self.emit_expr(inner, None))
                }
                UnOp::Some => {
                    let exp_ty = expected
                        .filter(|t| t.optional)
                        .map(|t| self.emit_type(t))
                        .unwrap_or_else(|| {
                            let (it, _) = self.infer_cpp_type(inner);
                            format!("Optional<{}>", it)
                        });
                    let inner_exp = expected.map(|t| {
                        let mut c = t.clone();
                        c.optional = false;
                        c
                    });
                    format!("{}({})", exp_ty, self.emit_expr(inner, inner_exp.as_ref()))
                }
                UnOp::Ok => {
                    let exp_ty = expected
                        .map(|t| self.emit_type(t))
                        .unwrap_or_else(|| "Result<int, int>".into());
                    let inner_exp = expected.and_then(|t| match &t.kind {
                        TypeKind::Named { args, .. } => args.first(),
                        _ => None,
                    });
                    format!("{}({})", exp_ty, self.emit_expr(inner, inner_exp))
                }
                UnOp::Err => {
                    let exp_ty = expected
                        .map(|t| self.emit_type(t))
                        .unwrap_or_else(|| "Result<int, int>".into());
                    let inner_exp = expected.and_then(|t| match &t.kind {
                        TypeKind::Named { args, .. } => args.get(1),
                        _ => None,
                    });
                    format!("{}(ErrTag(), {})", exp_ty, self.emit_expr(inner, inner_exp))
                }
            },
            ExprKind::Match { value, arms } => {
                let (vcpp, vref) = self.infer_cpp_type(value);
                let v_str = self.emit_expr(value, None);
                let ret_cpp = expected
                    .map(|t| self.emit_type(t))
                    .or_else(|| arms.first().map(|a| self.infer_cpp_type(&a.value).0))
                    .unwrap_or_else(|| "int".into());
                let mut out = format!(
                    "[&]() -> {} {{ const {}& _cb_m = ({}); ",
                    ret_cpp, vcpp, v_str
                );
                let mut first = true;
                for arm in arms {
                    let kw = if first { "if" } else { "else if" };
                    let (cond_opt, bind_opt) = match &arm.pat {
                        MatchPat::Wildcard => (None, None),
                        MatchPat::Nil => (Some("!_cb_m.has".into()), None),
                        MatchPat::Some(name) => {
                            let inner_t = vref.clone().map(|mut t| {
                                t.optional = false;
                                t
                            });
                            (Some("_cb_m.has".into()), Some((name.clone(), "_cb_m.value".to_string(), inner_t)))
                        }
                        MatchPat::Ok(name) => {
                            let inner_t = vref.clone().and_then(|t| match t.kind {
                                TypeKind::Named { args, .. } => args.first().cloned(),
                                _ => None,
                            });
                            (Some("_cb_m.is_ok".into()), Some((name.clone(), "_cb_m.value".to_string(), inner_t)))
                        }
                        MatchPat::Err(name) => {
                            let inner_t = vref.clone().and_then(|t| match t.kind {
                                TypeKind::Named { args, .. } => args.get(1).cloned(),
                                _ => None,
                            });
                            (Some("!_cb_m.is_ok".into()), Some((name.clone(), "_cb_m.error".to_string(), inner_t)))
                        }
                        MatchPat::DotEnum(variant) => {
                            let raw_ename = match vref.as_ref().map(|t| &t.kind) {
                                Some(TypeKind::Named { name, .. }) => name.clone(),
                                _ => String::new(),
                            };
                            let ename = Self::escape_ident(&raw_ename);
                            let vesc = Self::escape_ident(variant);
                            if self.payload_enums.contains(&raw_ename) {
                                (Some(format!("_cb_m._tag == {}::Tag::{}", ename, vesc)), None)
                            } else {
                                (Some(format!("_cb_m == {}::{}", ename, vesc)), None)
                            }
                        }
                        MatchPat::QualEnum { enum_name, variant } => {
                            let ename = Self::escape_ident(enum_name);
                            let vesc = Self::escape_ident(variant);
                            if self.payload_enums.contains(enum_name) {
                                (Some(format!("_cb_m._tag == {}::Tag::{}", ename, vesc)), None)
                            } else {
                                (Some(format!("_cb_m == {}::{}", ename, vesc)), None)
                            }
                        }
                        MatchPat::EnumPayload {
                            enum_name,
                            variant,
                            binding,
                        } => {
                            let raw_ename = if let Some(en) = enum_name {
                                en.clone()
                            } else if let Some(TypeKind::Named { name, .. }) =
                                vref.as_ref().map(|t| &t.kind)
                            {
                                name.clone()
                            } else {
                                String::new()
                            };
                            let ename = Self::escape_ident(&raw_ename);
                            let vesc = Self::escape_ident(variant);
                            let iref = self
                                .enum_payload_refs
                                .get(&(raw_ename, variant.clone()))
                                .cloned();
                            let bind = if binding == "_" {
                                None
                            } else {
                                Some((binding.clone(), format!("_cb_m._v_{}", vesc), iref))
                            };
                            (
                                Some(format!("_cb_m._tag == {}::Tag::{}", ename, vesc)),
                                bind,
                            )
                        }
                        MatchPat::Int(n) => (Some(format!("_cb_m == {}", n)), None),
                        MatchPat::Bool(b) => (Some(format!("_cb_m == {}", if *b { "true" } else { "false" })), None),
                        MatchPat::Char(c) => (Some(format!("_cb_m == '{}'", c)), None),
                        MatchPat::Or(pats) => {
                            let conds: Vec<String> = pats
                                .iter()
                                .filter_map(|p| self.emit_match_pat_simple(p, vref.as_ref()))
                                .collect();
                            if conds.is_empty() {
                                (None, None)
                            } else {
                                (Some(format!("({})", conds.join(" || "))), None)
                            }
                        }
                    };
                    let cond_opt = if let Some(g) = &arm.guard {
                        let g_expr = if let Some((bname, field, iref)) = &bind_opt {
                            let icpp = iref
                                .as_ref()
                                .map(|t| self.emit_type(t))
                                .unwrap_or_else(|| "auto".into());
                            self.locals.push(HashMap::new());
                            self.locals.last_mut().unwrap().insert(
                                bname.clone(),
                                LocalInfo {
                                    cpp_ty: icpp.clone(),
                                    ty_ref: iref.clone(),
                                },
                            );
                            let gs = self.emit_expr(g, None);
                            self.locals.pop();
                            format!(
                                "[&](const {}& {}) {{ return ({}); }}({})",
                                icpp,
                                Self::escape_ident(bname),
                                gs,
                                field
                            )
                        } else {
                            format!("({})", self.emit_expr(g, None))
                        };
                        match cond_opt {
                            Some(c) => Some(format!("({}) && {}", c, g_expr)),
                            None => Some(g_expr),
                        }
                    } else {
                        cond_opt
                    };
                    match cond_opt {
                        Some(cond) => out.push_str(&format!("{} ({}) {{ ", kw, cond)),
                        None if first => out.push_str("{ "),
                        None => out.push_str("else { "),
                    }
                    first = false;
                    let mut arm_body = String::new();
                    if let Some((bname, field, iref)) = bind_opt {
                        let icpp = iref
                            .as_ref()
                            .map(|t| self.emit_type(t))
                            .unwrap_or_else(|| "auto".into());
                        arm_body.push_str(&format!(
                            "const {}& {} = {}; ",
                            icpp,
                            Self::escape_ident(&bname),
                            field
                        ));
                    }
                    arm_body.push_str(&format!("return {}; }} ", self.emit_expr(&arm.value, expected)));
                    out.push_str(&arm_body);
                }
                out.push_str(&format!("return {}(); }}()", ret_cpp));
                out
            }
            ExprKind::InRange { value, start, end } => {
                let (vcpp, vref) = self.infer_cpp_type(value);
                let v_str = self.emit_expr(value, None);
                let s_str = self.emit_expr(start, vref.as_ref());
                let e_str = self.emit_expr(end, vref.as_ref());
                if matches!(value.kind, ExprKind::Ident(_)) {
                    format!("(({} >= ({})) && ({} < ({})))", v_str, s_str, v_str, e_str)
                } else {
                    format!(
                        "[&]() -> bool {{ const {} _cb_v = ({}); return (_cb_v >= ({})) && (_cb_v < ({})); }}()",
                        vcpp, v_str, s_str, e_str
                    )
                }
            }
            ExprKind::DotEnum(variant) => {
                if let Some(TypeRef {
                    kind: TypeKind::Named { name, .. },
                    ..
                }) = expected
                {
                    if self.payload_enums.contains(name) {
                        format!(
                            "{}::{}()",
                            Self::escape_ident(name),
                            Self::escape_ident(variant)
                        )
                    } else {
                        format!(
                            "{}::{}",
                            Self::escape_ident(name),
                            Self::escape_ident(variant)
                        )
                    }
                } else {
                    Self::escape_ident(variant)
                }
            }
            ExprKind::Binary { op, lhs, rhs } => {
                if *op == BinOp::Pow {
                    let (lcpp, lref) = self.infer_cpp_type(lhs);
                    let (_, rref) = self.infer_cpp_type(rhs);
                    let is_float = matches!(
                        lref.as_ref().map(|t| &t.kind),
                        Some(TypeKind::Named { name, .. }) if name == "f32" || name == "f64"
                    ) || matches!(
                        rref.as_ref().map(|t| &t.kind),
                        Some(TypeKind::Named { name, .. }) if name == "f32" || name == "f64"
                    ) || matches!(
                        expected.map(|t| &t.kind),
                        Some(TypeKind::Named { name, .. }) if name == "f32" || name == "f64"
                    );
                    let target_ref = expected.or(lref.as_ref());
                    let ls = self.emit_expr(lhs, target_ref);
                    let rs = self.emit_expr(rhs, target_ref);
                    if is_float {
                        let fty = expected.map(|t| self.emit_type(t)).unwrap_or(lcpp);
                        return format!("static_cast<{}>(std::pow({}, {}))", fty, ls, rs);
                    } else {
                        let ity = expected.map(|t| self.emit_type(t)).unwrap_or(lcpp);
                        return format!("cb_pow_i<{}>({}, {})", ity, ls, rs);
                    }
                }
                let lhs_exp = if matches!(lhs.kind, ExprKind::DotEnum(_)) {
                    let (_, rref) = self.infer_cpp_type(rhs);
                    rref
                } else {
                    expected.cloned()
                };
                let rhs_exp = if matches!(rhs.kind, ExprKind::DotEnum(_)) {
                    let (_, lref) = self.infer_cpp_type(lhs);
                    lref
                } else {
                    expected.cloned()
                };
                if matches!(op, BinOp::Eq | BinOp::Ne)
                    && self.infer_cpp_type(lhs).0 == "const char*"
                    && self.infer_cpp_type(rhs).0 == "const char*"
                {
                    let ls = self.emit_expr(lhs, None);
                    let rs = self.emit_expr(rhs, None);
                    return if *op == BinOp::Eq {
                        format!("cb_str_eq({}, {})", ls, rs)
                    } else {
                        format!("(!cb_str_eq({}, {}))", ls, rs)
                    };
                }
                let sym = match op {
                    BinOp::Add => "+",
                    BinOp::Sub => "-",
                    BinOp::Mul => "*",
                    BinOp::Pow => "**",
                    BinOp::Div => "/",
                    BinOp::Mod => "%",
                    BinOp::Eq => "==",
                    BinOp::Ne => "!=",
                    BinOp::Lt => "<",
                    BinOp::Le => "<=",
                    BinOp::Gt => ">",
                    BinOp::Ge => ">=",
                    BinOp::And => "&&",
                    BinOp::Or => "||",
                    BinOp::BitAnd => "&",
                    BinOp::BitOr => "|",
                    BinOp::BitXor => "^",
                    BinOp::Shl => "<<",
                    BinOp::Shr => ">>",
                };
                let expr_s = format!(
                    "({} {} {})",
                    self.emit_expr(lhs, lhs_exp.as_ref()),
                    sym,
                    self.emit_expr(rhs, rhs_exp.as_ref())
                );
                if !op.is_comparison() && !matches!(op, BinOp::And | BinOp::Or) {
                    if let Some(TypeRef {
                        kind: TypeKind::Named { name, .. },
                        ..
                    }) = expected
                    {
                        if name == "i8" {
                            return format!("static_cast<signed char>({})", expr_s);
                        }
                        if name == "i16" {
                            return format!("static_cast<short>({})", expr_s);
                        }
                        if name == "u8" {
                            return format!("static_cast<unsigned char>({})", expr_s);
                        }
                        if name == "u16" {
                            return format!("static_cast<unsigned short>({})", expr_s);
                        }
                    }
                }
                expr_s
            }
            ExprKind::OrElse { lhs, rhs } => {
                let (lcpp, lref) = self.infer_cpp_type(lhs);
                let l_str = self.emit_expr(lhs, None);
                let is_result = matches!(
                    lref.as_ref().map(|t| &t.kind),
                    Some(TypeKind::Named { name, .. }) if name == "Result" && !lref.as_ref().unwrap().optional
                );
                let inner_ref = lref.and_then(|mut t| {
                    if t.optional {
                        t.optional = false;
                        Some(t)
                    } else if let TypeKind::Named { name, args } = t.kind {
                        if name == "Result" {
                            args.into_iter().next()
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                });
                let inner_cpp = inner_ref
                    .as_ref()
                    .map(|t| self.emit_type(t))
                    .unwrap_or_else(|| "int".into());
                let r_str = self.emit_expr(rhs, inner_ref.as_ref());
                let cond = if is_result { "_cb_o.is_ok" } else { "_cb_o.has" };
                let is_move_only_inner = inner_cpp == "String" || inner_cpp.starts_with("Vec<");
                if is_move_only_inner {
                    format!(
                        "[&]() -> {} {{ {} _cb_o = ({}); return {} ? static_cast<{}&&>(_cb_o.value) : ({}); }}()",
                        inner_cpp, lcpp, l_str, cond, inner_cpp, r_str
                    )
                } else {
                    format!(
                        "[&]() -> {} {{ const {}& _cb_o = ({}); return {} ? _cb_o.value : ({}); }}()",
                        inner_cpp, lcpp, l_str, cond, r_str
                    )
                }
            }
            ExprKind::Cast { expr: inner, ty } => {
                format!(
                    "static_cast<{}>({})",
                    self.emit_type(ty),
                    self.emit_expr(inner, None)
                )
            }
            ExprKind::Call { callee, args, arg_names } => {
                // Reorder named arguments to match callee's parameter declaration order
                let ordered_args: Vec<Expr> = if arg_names.iter().any(|n| n.is_some()) {
                    let pnames: Option<Vec<String>> = match &callee.kind {
                        ExprKind::Ident(name) => self.fn_param_names.get(name).cloned(),
                        ExprKind::Field { base, field } => {
                            let (bcpp, _) = self.infer_cpp_type(base);
                            let clean = bcpp.trim_end_matches('&').trim().to_string();
                            self.method_param_names.get(&(clean, field.clone())).cloned()
                        }
                        _ => None,
                    };
                    if let Some(names) = pnames {
                        let mut slots: Vec<Option<Expr>> = vec![None; args.len()];
                        for (i, (a, lbl)) in args.iter().zip(arg_names.iter()).enumerate() {
                            if let Some(l) = lbl {
                                if let Some(pos) = names.iter().position(|n| n == l) {
                                    if pos < slots.len() {
                                        slots[pos] = Some(a.clone());
                                    }
                                }
                            } else if i < slots.len() {
                                slots[i] = Some(a.clone());
                            }
                        }
                        if slots.iter().all(|s| s.is_some()) {
                            slots.into_iter().map(|s| s.unwrap()).collect()
                        } else {
                            args.clone()
                        }
                    } else {
                        args.clone()
                    }
                } else {
                    args.clone()
                };
                let args = &ordered_args;
                if let ExprKind::Field { base, field } = &callee.kind {
                    if let ExprKind::Ident(ename) = &base.kind {
                        if self.payload_enums.contains(ename) {
                            let a: Vec<String> =
                                args.iter().map(|x| self.emit_expr(x, None)).collect();
                            return format!(
                                "{}::{}({})",
                                Self::escape_ident(ename),
                                Self::escape_ident(field),
                                a.join(", ")
                            );
                        }
                    }
                }
                if let ExprKind::Ident(n) = &callee.kind {
                    if n == "print" || n == "println" {
                        let nl = n == "println";
                        if args.is_empty() {
                            return "printf(\"\\n\")".into();
                        }
                        match &args[0].kind {
                            ExprKind::FStr(parts) => {
                                let (fmt, pargs) = self.build_printf_fmt(parts, nl);
                                if pargs.is_empty() {
                                    return format!("printf(\"{}\")", fmt);
                                }
                                return format!("printf(\"{}\", {})", fmt, pargs.join(", "));
                            }
                            ExprKind::Str(s) => {
                                let fmt = Self::escape_printf_text(s);
                                if nl {
                                    return format!("printf(\"{}\\n\")", fmt);
                                }
                                return format!("printf(\"{}\")", fmt);
                            }
                            _ => {
                                let bty = self.infer_cpp_type(&args[0]).0;
                                let es = self.emit_expr(&args[0], None);
                                let val = if bty == "String" {
                                    format!("{}.as_str()", es)
                                } else {
                                    es
                                };
                                let tail = if nl { "\\n" } else { "" };
                                return format!("printf(\"%s{}\", {})", tail, val);
                            }
                        }
                    }
                }
                if let ExprKind::Field { base, field } = &callee.kind {
                    if field == "len" && args.is_empty() && self.infer_cpp_type(base).0 == "const char*" {
                        return format!("cb_str_len({})", self.emit_expr(base, None));
                    }
                    if matches!(&base.kind, ExprKind::Ident(n) if n == "String") {
                        let a: Vec<String> = args.iter().map(|x| self.emit_expr(x, None)).collect();
                        return format!("String::{}({})", field, a.join(", "));
                    }
                    if matches!(&base.kind, ExprKind::Ident(n) if n == "Vec") && field == "new" {
                        let vty = expected
                            .map(|t| self.emit_type(t))
                            .unwrap_or_else(|| "Vec<int>".into());
                        return format!("{}()", vty);
                    }
                    if matches!(&base.kind, ExprKind::Ident(n) if n == "Box") && field == "new" {
                        let elem_exp = expected.and_then(|t| match &t.kind {
                            TypeKind::Named { name, args } if name == "Box" => args.first(),
                            _ => None,
                        });
                        let (acpp, _) = args
                            .first()
                            .map(|a| self.infer_cpp_type(a))
                            .unwrap_or_else(|| ("int".into(), None));
                        let elem_cpp = elem_exp.map(|t| self.emit_type(t)).unwrap_or(acpp);
                        let arg_s = args
                            .first()
                            .map(|a| self.emit_expr(a, elem_exp))
                            .unwrap_or_default();
                        return format!("Box<{}>({})", elem_cpp, arg_s);
                    }
                    if matches!(&base.kind, ExprKind::Ident(n) if n == "HashMap") && field == "new" {
                        let mty = expected
                            .map(|t| self.emit_type(t))
                            .unwrap_or_else(|| "HashMap<int, int>".into());
                        return format!("{}()", mty);
                    }
                }
                let mut c = self.emit_expr(callee, None);
                let mut ext_kinds: Option<Vec<ParamKind>> = None;
                if let ExprKind::Ident(name) = &callee.kind {
                    if self.extern_fns.contains(name) {
                        c = format!("::{}", name);
                        ext_kinds = self.extern_fn_param_kinds.get(name).cloned();
                    } else if let Some(target) = self.fn_aliases.get(name) {
                        c = target.clone();
                    } else if self.current_struct.is_some()
                        && self.lookup_local(name).is_none()
                        && (self.fn_params.contains_key(name) || self.fn_rets.contains_key(name))
                    {
                        c = match &self.wrap_namespace {
                            Some(ns) => format!("::{}::{}", ns, c),
                            None => format!("::{}", c),
                        };
                    }
                }
                let p_types = if let ExprKind::Ident(name) = &callee.kind {
                    self.fn_params.get(name).cloned()
                } else {
                    None
                };
                let a: Vec<String> = args
                    .iter()
                    .enumerate()
                    .map(|(i, x)| {
                        let exp = p_types.as_ref().and_then(|ps| ps.get(i));
                        let rendered = self.emit_expr(x, exp);
                        let is_ref_ext_struct = ext_kinds
                            .as_ref()
                            .and_then(|ks| ks.get(i))
                            .map(|k| matches!(k, ParamKind::Brw | ParamKind::Mut))
                            .unwrap_or(false)
                            && exp
                                .map(|t| matches!(&t.kind, TypeKind::Named { name, .. } if self.extern_structs.contains(name)))
                                .unwrap_or(false);
                        if is_ref_ext_struct {
                            format!("&({})", rendered)
                        } else {
                            rendered
                        }
                    })
                    .collect();
                format!("{}({})", c, a.join(", "))
            }
            ExprKind::SuperCall { method, args } => {
                let parent = self
                    .current_struct
                    .as_ref()
                    .and_then(|s| self.structs.get(s))
                    .and_then(|sd| sd.decl.super_name.clone())
                    .unwrap_or_default();
                let a: Vec<String> = args.iter().map(|x| self.emit_expr(x, None)).collect();
                format!(
                    "{}::{}({})",
                    Self::escape_ident(&parent),
                    Self::escape_ident(method),
                    a.join(", ")
                )
            }
            ExprKind::Field { base, field } => {
                if let ExprKind::Ident(n) = &base.kind {
                    if let Some(cpp_ns) = self.imported_mods.get(n) {
                        return format!(
                            "{}::{}",
                            cpp_ns,
                            Self::escape_ident(field)
                        );
                    }
                    if self.enums.contains(n) {
                        if self.payload_enums.contains(n) {
                            return format!(
                                "{}::{}()",
                                Self::escape_ident(n),
                                Self::escape_ident(field)
                            );
                        }
                        return format!(
                            "{}::{}",
                            Self::escape_ident(n),
                            Self::escape_ident(field)
                        );
                    }
                    if n == "self" {
                        return format!("this->{}", Self::escape_ident(field));
                    }
                }
                format!(
                    "{}.{}",
                    self.emit_expr(base, None),
                    Self::escape_ident(field)
                )
            }
            ExprKind::Index { base, index } => {
                if self.infer_cpp_type(base).0 == "const char*" {
                    format!(
                        "static_cast<uint8_t>(({})[{}])",
                        self.emit_expr(base, None),
                        self.emit_expr(index, None)
                    )
                } else {
                    format!(
                        "{}[{}]",
                        self.emit_expr(base, None),
                        self.emit_expr(index, None)
                    )
                }
            }
            ExprKind::ObjLit { name, fields, .. } => {
                let (pf, of) = self.all_fields(name);
                let mut ordered = pf;
                ordered.extend(of);
                let provided: HashMap<&str, &Expr> = fields
                    .iter()
                    .map(|f| (f.name.as_str(), &f.value))
                    .collect();
                let mut args = Vec::new();
                for f in &ordered {
                    if let Some(val_expr) = provided.get(f.name.as_str()) {
                        args.push(self.emit_expr(val_expr, Some(&f.ty)));
                    } else {
                        let def = match &f.default {
                            Some(d) => self.emit_expr(d, Some(&f.ty)),
                            None => self.default_value_for(&f.ty),
                        };
                        args.push(def);
                    }
                }
                if self.extern_structs.contains(name) {
                    format!("::{}{{ {} }}", Self::escape_ident(name), args.join(", "))
                } else {
                    format!("{}({})", Self::escape_ident(name), args.join(", "))
                }
            }
            ExprKind::ArrayLit(elems) => {
                let e: Vec<String> = elems.iter().map(|x| self.emit_expr(x, None)).collect();
                format!("{{ {{ {} }} }}", e.join(", "))
            }
            ExprKind::Tuple(elems) => {
                let exp_elems = match expected {
                    Some(TypeRef {
                        kind: TypeKind::Tuple(es),
                        ..
                    }) => Some(es),
                    _ => None,
                };
                let parts: Vec<String> = elems
                    .iter()
                    .enumerate()
                    .map(|(i, el)| self.emit_expr(el, exp_elems.and_then(|es| es.get(i))))
                    .collect();
                format!("cb_make_tuple({})", parts.join(", "))
            }
            ExprKind::Lambda {
                params,
                ret_ty,
                expr_body,
                block_body,
            } => {
                let pstrs: Vec<String> = params
                    .iter()
                    .map(|p| {
                        let ty = p
                            .ty
                            .as_ref()
                            .map(|t| self.emit_type(t))
                            .unwrap_or_else(|| "int".into());
                        let nm = Self::escape_ident(&p.name);
                        match p.kind {
                            ParamKind::Mut => format!("{}& {}", ty, nm),
                            ParamKind::Brw => format!("const {}& {}", ty, nm),
                            _ => format!("{} {}", ty, nm),
                        }
                    })
                    .collect();
                let ret_clause = match ret_ty {
                    Some(r) => format!(" -> {}", self.emit_type(r)),
                    None => String::new(),
                };
                let body_str = if let Some(eb) = expr_body {
                    format!("return {};", self.emit_expr(eb, ret_ty.as_ref()))
                } else if let Some(bb) = block_body {
                    let prev_ret = self.current_ret.clone();
                    self.current_ret = ret_ty.clone();
                    let out = self.emit_stmts(&bb.stmts, 0);
                    self.current_ret = prev_ret;
                    out.trim().to_string()
                } else {
                    String::new()
                };
                format!("[&]({}){} {{ {} }}", pstrs.join(", "), ret_clause, body_str)
            }
            ExprKind::RawExpr(raw) => self.emit_raw_lambda(raw),
        }
    }

}
