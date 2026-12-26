use std::collections::HashMap;

use crate::ast::*;

use super::{Codegen, LocalInfo};

impl Codegen {

    pub(super) fn emit_stmts(&mut self, stmts: &[Stmt], indent: usize) -> String {
        let mut out = String::new();
        for s in stmts {
            out.push_str(&self.emit_stmt(s, indent));
        }
        out
    }

    pub(super) fn emit_stmt(&mut self, stmt: &Stmt, indent: usize) -> String {
        let pad = "    ".repeat(indent);
        match stmt {
            Stmt::Let {
                is_var,
                name,
                ty,
                init,
                ..
            } => {
                let (cpp_ty, resolved_ref) = if let Some(tr) = ty {
                    (self.emit_type(tr), Some(tr.clone()))
                } else {
                    self.infer_cpp_type(init)
                };
                let expr_str = self.emit_expr(init, resolved_ref.as_ref());
                if !*is_var && name == "_" {
                    return format!("{}static_cast<void>({});\n", pad, expr_str);
                }
                self.locals.last_mut().unwrap().insert(
                    name.clone(),
                    LocalInfo {
                        cpp_ty: cpp_ty.clone(),
                        ty_ref: resolved_ref,
                    },
                );
                if *is_var {
                    format!(
                        "{}{} {} = {};\n",
                        pad,
                        cpp_ty,
                        Self::escape_ident(name),
                        expr_str
                    )
                } else if cpp_ty.ends_with('*') {
                    format!(
                        "{}{} const {} = {};\n",
                        pad,
                        cpp_ty,
                        Self::escape_ident(name),
                        expr_str
                    )
                } else {
                    format!(
                        "{}const {} {} = {};\n",
                        pad,
                        cpp_ty,
                        Self::escape_ident(name),
                        expr_str
                    )
                }
            }
            Stmt::LetTuple {
                is_var,
                names,
                init,
                ..
            } => {
                let (icpp, iref) = self.infer_cpp_type(init);
                let istr = self.emit_expr(init, None);
                let elem_refs = match iref {
                    Some(TypeRef {
                        kind: TypeKind::Tuple(es),
                        ..
                    }) => es,
                    _ => Vec::new(),
                };
                let id = self.defer_id;
                self.defer_id += 1;
                let tmp = format!("_cb_tup_{}", id);
                let mut out = format!("{}const {} {} = ({});\n", pad, icpp, tmp, istr);
                let qual = if *is_var { "" } else { "const " };
                for (i, n) in names.iter().enumerate() {
                    if n == "_" {
                        continue;
                    }
                    let er = elem_refs.get(i).cloned();
                    let ec = er
                        .as_ref()
                        .map(|t| self.emit_type(t))
                        .unwrap_or_else(|| "auto".into());
                    out.push_str(&format!(
                        "{}{}{} {} = {}.v{};\n",
                        pad,
                        qual,
                        ec,
                        Self::escape_ident(n),
                        tmp,
                        i
                    ));
                    self.locals.last_mut().unwrap().insert(
                        n.clone(),
                        LocalInfo {
                            cpp_ty: ec,
                            ty_ref: er,
                        },
                    );
                }
                out
            }
            Stmt::LetOrElse {
                is_var,
                name,
                ty,
                value,
                diverge,
                ..
            } => {
                let (vcpp, vref) = self.infer_cpp_type(value);
                let v_str = self.emit_expr(value, None);
                let is_result = matches!(
                    vref.as_ref().map(|t| &t.kind),
                    Some(TypeKind::Named { name, .. }) if name == "Result" && !vref.as_ref().unwrap().optional
                );
                let inner_ref = if let Some(tr) = ty {
                    Some(tr.clone())
                } else {
                    vref.and_then(|mut t| {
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
                    })
                };
                let inner_cpp = inner_ref
                    .as_ref()
                    .map(|t| self.emit_type(t))
                    .unwrap_or_else(|| "int".into());
                let id = self.defer_id;
                self.defer_id += 1;
                let tmp_name = format!("_cb_o_{}", id);
                let cond = if is_result {
                    format!("!{}.is_ok", tmp_name)
                } else {
                    format!("!{}.has", tmp_name)
                };
                let mut out = format!("{}const {} {} = ({});\n", pad, vcpp, tmp_name, v_str);
                let div_str = self.emit_stmt(diverge, 0).trim().to_string();
                out.push_str(&format!("{}if ({}) {{ {} }}\n", pad, cond, div_str));
                if !*is_var && name == "_" {
                    out.push_str(&format!("{}static_cast<void>({}.value);\n", pad, tmp_name));
                } else {
                    let qual = if *is_var { "" } else { "const " };
                    out.push_str(&format!(
                        "{}{}{} {} = {}.value;\n",
                        pad,
                        qual,
                        inner_cpp,
                        Self::escape_ident(name),
                        tmp_name
                    ));
                    self.locals.last_mut().unwrap().insert(
                        name.clone(),
                        LocalInfo {
                            cpp_ty: inner_cpp,
                            ty_ref: inner_ref,
                        },
                    );
                }
                out
            }
            Stmt::LetElseErr {
                is_var,
                name,
                ty,
                value,
                err_name,
                body,
                ..
            } => {
                let (vcpp, vref) = self.infer_cpp_type(value);
                let v_str = self.emit_expr(value, None);
                let (ok_ref, err_ref) = match vref {
                    Some(TypeRef {
                        kind: TypeKind::Named { name: ref n, ref args },
                        ..
                    }) if n == "Result" && args.len() == 2 => {
                        (Some(args[0].clone()), Some(args[1].clone()))
                    }
                    _ => (None, None),
                };
                let inner_ref = ty.clone().or(ok_ref);
                let inner_cpp = inner_ref
                    .as_ref()
                    .map(|t| self.emit_type(t))
                    .unwrap_or_else(|| "int".into());
                let err_cpp = err_ref
                    .as_ref()
                    .map(|t| self.emit_type(t))
                    .unwrap_or_else(|| "int".into());
                let id = self.defer_id;
                self.defer_id += 1;
                let tmp_name = format!("_cb_res_{}", id);
                let mut out = format!("{}const {} {} = ({});\n", pad, vcpp, tmp_name, v_str);
                out.push_str(&format!("{}if (!{}.is_ok) {{\n", pad, tmp_name));
                self.locals.push(HashMap::new());
                if err_name != "_" {
                    out.push_str(&format!(
                        "{}    const {}& {} = {}.error;\n",
                        pad,
                        err_cpp,
                        Self::escape_ident(err_name),
                        tmp_name
                    ));
                    self.locals.last_mut().unwrap().insert(
                        err_name.clone(),
                        LocalInfo {
                            cpp_ty: err_cpp,
                            ty_ref: err_ref,
                        },
                    );
                }
                out.push_str(&self.emit_stmts(&body.stmts, indent + 1));
                self.locals.pop();
                out.push_str(&format!("{}}}\n", pad));
                if !*is_var && name == "_" {
                    out.push_str(&format!("{}static_cast<void>({}.value);\n", pad, tmp_name));
                } else {
                    let qual = if *is_var { "" } else { "const " };
                    out.push_str(&format!(
                        "{}{}{} {} = {}.value;\n",
                        pad,
                        qual,
                        inner_cpp,
                        Self::escape_ident(name),
                        tmp_name
                    ));
                    self.locals.last_mut().unwrap().insert(
                        name.clone(),
                        LocalInfo {
                            cpp_ty: inner_cpp,
                            ty_ref: inner_ref,
                        },
                    );
                }
                out
            }
            Stmt::Borrow {
                is_mut, name, init, ..
            } => {
                let (cpp_ty, resolved_ref) = self.infer_cpp_type(init);
                let expr_str = self.emit_expr(init, None);
                self.locals.last_mut().unwrap().insert(
                    name.clone(),
                    LocalInfo {
                        cpp_ty: cpp_ty.clone(),
                        ty_ref: resolved_ref,
                    },
                );
                if *is_mut {
                    format!(
                        "{}{}& {} = {};\n",
                        pad,
                        cpp_ty,
                        Self::escape_ident(name),
                        expr_str
                    )
                } else {
                    format!(
                        "{}const {}& {} = {};\n",
                        pad,
                        cpp_ty,
                        Self::escape_ident(name),
                        expr_str
                    )
                }
            }
            Stmt::Assign { target, value, .. } => {
                let t = self.emit_expr(target, None);
                let (_, exp) = self.infer_cpp_type(target);
                let v = self.emit_expr(value, exp.as_ref());
                format!("{}{} = {};\n", pad, t, v)
            }
            Stmt::Expr(e) => {
                format!("{}{};\n", pad, self.emit_expr(e, None))
            }
            Stmt::Return { value, .. } => {
                if let Some(e) = value {
                    let exp = self.current_ret.clone();
                    format!("{}return {};\n", pad, self.emit_expr(e, exp.as_ref()))
                } else {
                    format!("{}return;\n", pad)
                }
            }
            Stmt::Break(_) => format!("{}break;\n", pad),
            Stmt::Continue(_) => format!("{}continue;\n", pad),
            Stmt::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                let mut out = format!("{}if ({}) {{\n", pad, self.emit_cond(cond));
                self.locals.push(HashMap::new());
                out.push_str(&self.emit_stmts(&then_block.stmts, indent + 1));
                self.locals.pop();
                if let Some(eb) = else_block {
                    out.push_str(&format!("{}}} else {{\n", pad));
                    self.locals.push(HashMap::new());
                    out.push_str(&self.emit_stmts(&eb.stmts, indent + 1));
                    self.locals.pop();
                }
                out.push_str(&format!("{}}}\n", pad));
                out
            }
            Stmt::IfLet {
                is_mut,
                kind,
                name,
                value,
                body,
                ..
            } => {
                let v_str = self.emit_expr(value, None);
                let (_, v_ref) = self.infer_cpp_type(value);
                let (cond, field, inner_ref) = match kind {
                    IfLetKind::Optional => {
                        let inner = v_ref.map(|mut t| {
                            t.optional = false;
                            t
                        });
                        (format!("{}.has", v_str), "value", inner)
                    }
                    IfLetKind::Ok => {
                        let inner = v_ref.and_then(|t| match t.kind {
                            TypeKind::Named { args, .. } => args.first().cloned(),
                            _ => None,
                        });
                        (format!("{}.is_ok", v_str), "value", inner)
                    }
                    IfLetKind::Err => {
                        let inner = v_ref.and_then(|t| match t.kind {
                            TypeKind::Named { args, .. } => args.get(1).cloned(),
                            _ => None,
                        });
                        (format!("!{}.is_ok", v_str), "error", inner)
                    }
                };
                let inner_cpp = inner_ref
                    .as_ref()
                    .map(|t| self.emit_type(t))
                    .unwrap_or_else(|| "auto".into());
                let bind_ty = if *is_mut {
                    format!("{}&", inner_cpp)
                } else {
                    format!("const {}&", inner_cpp)
                };
                let mut out = format!("{}if ({}) {{\n", pad, cond);
                let inner_pad = "    ".repeat(indent + 1);
                out.push_str(&format!(
                    "{}{} {} = {}.{};\n",
                    inner_pad,
                    bind_ty,
                    Self::escape_ident(name),
                    v_str,
                    field
                ));
                self.locals.push(HashMap::new());
                self.locals.last_mut().unwrap().insert(
                    name.clone(),
                    LocalInfo {
                        cpp_ty: inner_cpp,
                        ty_ref: inner_ref,
                    },
                );
                out.push_str(&self.emit_stmts(&body.stmts, indent + 1));
                self.locals.pop();
                out.push_str(&format!("{}}}\n", pad));
                out
            }
            Stmt::While { cond, body, .. } => {
                let mut out = format!("{}while ({}) {{\n", pad, self.emit_cond(cond));
                self.locals.push(HashMap::new());
                out.push_str(&self.emit_stmts(&body.stmts, indent + 1));
                self.locals.pop();
                out.push_str(&format!("{}}}\n", pad));
                out
            }
            Stmt::ForEach {
                index_var,
                is_mut,
                var,
                iter,
                body,
                ..
            } => {
                let id = self.defer_id;
                self.defer_id += 1;
                let it_name = format!("_cb_it_{}", id);
                let idx_name = match index_var {
                    Some(iv) if iv != "_" => Self::escape_ident(iv),
                    _ => format!("_cb_idx_{}", id),
                };
                let iter_expr = self.emit_expr(iter, None);
                let elem_ref = if let ExprKind::Ident(n) = &iter.kind {
                    self.lookup_local(n).and_then(|li| {
                        li.ty_ref.as_ref().and_then(|tr| match &tr.kind {
                            TypeKind::Array { elem, .. } => Some((**elem).clone()),
                            TypeKind::Named { name, args }
                                if (name == "Vec" || name == "Span") && args.len() == 1 =>
                            {
                                Some(args[0].clone())
                            }
                            _ => None,
                        })
                    })
                } else {
                    None
                };
                let mut out = format!("{}{{\n", pad);
                if let ExprKind::ArrayLit(elems) = &iter.kind {
                    if let Some(first) = elems.first() {
                        let fexpr = self.emit_expr(first, None);
                        let qual = if *is_mut { "" } else { "const " };
                        out.push_str(&format!(
                            "{}    {}Array<decltype({}), {}UL> {} = {};\n",
                            pad,
                            qual,
                            fexpr,
                            elems.len(),
                            it_name,
                            iter_expr
                        ));
                    } else {
                        out.push_str(&format!(
                            "{}    const Array<int, 0UL> {} = {{}};\n",
                            pad, it_name
                        ));
                    }
                } else {
                    out.push_str(&format!("{}    auto&& {} = {};\n", pad, it_name, iter_expr));
                }
                out.push_str(&format!(
                    "{}    for (uintptr_t {} = 0UL; {} < {}.len(); ++{}) {{\n",
                    pad, idx_name, idx_name, it_name, idx_name
                ));
                let vn = if var == "_" {
                    format!("_cb_el_{}", id)
                } else {
                    Self::escape_ident(var)
                };
                let ref_qual = if *is_mut { "auto&" } else { "const auto&" };
                out.push_str(&format!(
                    "{}        {} {} = {}[{}];\n",
                    pad, ref_qual, vn, it_name, idx_name
                ));
                self.locals.push(HashMap::new());
                if let Some(iv) = index_var {
                    if iv != "_" {
                        self.locals.last_mut().unwrap().insert(
                            iv.clone(),
                            LocalInfo {
                                cpp_ty: "uintptr_t".into(),
                                ty_ref: Some(TypeRef {
                                    kind: TypeKind::Named {
                                        name: "usize".into(),
                                        args: vec![],
                                    },
                                    optional: false,
                                    span: Span::new(1, 1),
                                }),
                            },
                        );
                    }
                }
                if var != "_" {
                    let cpp_ty = elem_ref
                        .as_ref()
                        .map(|tr| self.emit_type(tr))
                        .unwrap_or_else(|| "auto".into());
                    self.locals.last_mut().unwrap().insert(
                        var.clone(),
                        LocalInfo {
                            cpp_ty,
                            ty_ref: elem_ref,
                        },
                    );
                }
                out.push_str(&self.emit_stmts(&body.stmts, indent + 2));
                self.locals.pop();
                out.push_str(&format!("{}    }}\n{}}}\n", pad, pad));
                out
            }
            Stmt::For {
                var,
                start,
                end,
                inclusive,
                body,
                ..
            } => {
                let s = self.emit_expr(start, None);
                let e = self.emit_expr(end, None);
                let vn = if var == "_" {
                    let id = self.defer_id;
                    self.defer_id += 1;
                    format!("_cb_i_{}", id)
                } else {
                    Self::escape_ident(var)
                };
                let cmp = if *inclusive { "<=" } else { "<" };
                let mut out = format!(
                    "{}for (int {} = {}; {} {} ({}); ++{}) {{\n",
                    pad, vn, s, vn, cmp, e, vn
                );
                self.locals.push(HashMap::new());
                if var != "_" {
                    self.locals.last_mut().unwrap().insert(
                        var.clone(),
                        LocalInfo {
                            cpp_ty: "int".into(),
                            ty_ref: Some(TypeRef {
                                kind: TypeKind::Named {
                                    name: "i32".into(),
                                    args: vec![],
                                },
                                optional: false,
                                span: Span::new(1, 1),
                            }),
                        },
                    );
                }
                out.push_str(&self.emit_stmts(&body.stmts, indent + 1));
                self.locals.pop();
                out.push_str(&format!("{}}}\n", pad));
                out
            }
            Stmt::Defer { body, .. } => {
                let id = self.defer_id;
                self.defer_id += 1;
                let mut out = format!("{}auto _cb_defer_{} = cb_make_defer([&]() {{\n", pad, id);
                self.locals.push(HashMap::new());
                out.push_str(&self.emit_stmts(&body.stmts, indent + 1));
                self.locals.pop();
                out.push_str(&format!("{}}});\n", pad));
                out
            }
            Stmt::Match { value, arms, .. } => {
                let (vcpp, vref) = self.infer_cpp_type(value);
                let v_str = self.emit_expr(value, None);
                let mut out = format!("{}{{\n", pad);
                let inner_pad = "    ".repeat(indent + 1);
                out.push_str(&format!("{}const {}& _cb_m = ({});\n", inner_pad, vcpp, v_str));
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
                        Some(cond) => out.push_str(&format!("{}{} ({}) {{\n", inner_pad, kw, cond)),
                        None if first => out.push_str(&format!("{}{{\n", inner_pad)),
                        None => out.push_str(&format!("{}else {{\n", inner_pad)),
                    }
                    first = false;
                    self.locals.push(HashMap::new());
                    if let Some((bname, field, iref)) = bind_opt {
                        let icpp = iref
                            .as_ref()
                            .map(|t| self.emit_type(t))
                            .unwrap_or_else(|| "auto".into());
                        let body_pad = "    ".repeat(indent + 2);
                        out.push_str(&format!(
                            "{}const {}& {} = {};\n",
                            body_pad,
                            icpp,
                            Self::escape_ident(&bname),
                            field
                        ));
                        self.locals.last_mut().unwrap().insert(
                            bname,
                            LocalInfo {
                                cpp_ty: icpp,
                                ty_ref: iref,
                            },
                        );
                    }
                    out.push_str(&self.emit_stmts(&arm.body.stmts, indent + 2));
                    self.locals.pop();
                    out.push_str(&format!("{}}}\n", inner_pad));
                }
                out.push_str(&format!("{}}}\n", pad));
                out
            }
            Stmt::Block(b) => {
                let mut out = format!("{}{{\n", pad);
                self.locals.push(HashMap::new());
                out.push_str(&self.emit_stmts(&b.stmts, indent + 1));
                self.locals.pop();
                out.push_str(&format!("{}}}\n", pad));
                out
            }
            Stmt::Raw(raw) => {
                format!("{}{};\n", pad, self.emit_raw_lambda(raw))
            }
        }
    }

}
