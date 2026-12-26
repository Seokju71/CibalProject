use std::collections::HashMap;

use crate::ast::*;

use super::{Codegen, StructDef};

impl Codegen {

    pub(super) fn cfg_macro(cond: &str) -> String {
        match cond {
            "linux" => "defined(__linux__)".into(),
            "unix" => "defined(__unix__)".into(),
            "windows" => "defined(_WIN32)".into(),
            "macos" => "defined(__APPLE__)".into(),
            "debug" => "!defined(NDEBUG)".into(),
            other => format!("defined(CB_CFG_{})", other.to_ascii_uppercase()),
        }
    }

    pub(super) fn template_header(params: &[String]) -> String {
        let ps: Vec<String> = params
            .iter()
            .map(|p| format!("typename {}", Self::escape_ident(p)))
            .collect();
        format!("template<{}>\n", ps.join(", "))
    }

    pub(super) fn all_fields(&self, name: &str) -> (Vec<FieldDecl>, Vec<FieldDecl>) {
        let Some(sd) = self.structs.get(name) else {
            return (Vec::new(), Vec::new());
        };
        let parent_fields = if let Some(parent) = &sd.decl.super_name {
            let (gp, pf) = self.all_fields(parent);
            let mut all = gp;
            all.extend(pf);
            all
        } else {
            Vec::new()
        };
        (parent_fields, sd.decl.fields.clone())
    }


    pub(super) fn emit_struct_header(&mut self, sd: &StructDef) -> String {
        let s = &sd.decl;
        let mut out = String::new();
        let is_template = !s.type_params.is_empty();
        if is_template {
            for wb in &s.where_bounds {
                out.push_str(&format!("// where {}: {}\n", wb.param, wb.bound));
            }
            out.push_str(&Self::template_header(&s.type_params));
        }
        let sname = Self::escape_ident(&s.name);
        if let Some(parent) = &s.super_name {
            out.push_str(&format!(
                "struct {} : {} {{\n",
                sname,
                Self::escape_ident(parent)
            ));
        } else {
            out.push_str(&format!("struct {} {{\n", sname));
        }

        for f in &s.fields {
            out.push_str(&format!(
                "    {} {};\n",
                self.emit_type(&f.ty),
                Self::escape_ident(&f.name)
            ));
        }

        // Constructor declaration (with default args ONLY in .h)
        let (parent_fields, own_fields) = self.all_fields(&s.name);
        let mut all_ctor_fields = parent_fields.clone();
        all_ctor_fields.extend(own_fields.clone());
        let has_result_field = all_ctor_fields.iter().any(|f| Self::is_result_ref(&f.ty));

        let ctor_params: Vec<String> = all_ctor_fields
            .iter()
            .map(|f| {
                let ty = self.emit_type(&f.ty);
                let nm = Self::escape_ident(&f.name);
                if has_result_field {
                    format!("{} {}", ty, nm)
                } else {
                    let def = match &f.default {
                        Some(d) => self.emit_expr(d, Some(&f.ty)),
                        None => self.default_value_for(&f.ty),
                    };
                    format!("{} {} = {}", ty, nm, def)
                }
            })
            .collect();

        if is_template {
            let init_list: Vec<String> = own_fields
                .iter()
                .map(|f| {
                    let nm = Self::escape_ident(&f.name);
                    let fty = self.emit_type(&f.ty);
                    format!("{}(static_cast<{}&&>({}))", nm, fty, nm)
                })
                .collect();
            if init_list.is_empty() {
                out.push_str(&format!(
                    "    explicit {}({}) {{}}\n",
                    sname,
                    ctor_params.join(", ")
                ));
            } else {
                out.push_str(&format!(
                    "    explicit {}({}) : {} {{}}\n",
                    sname,
                    ctor_params.join(", "),
                    init_list.join(", ")
                ));
            }
        } else {
            out.push_str(&format!(
                "    explicit {}({});\n",
                sname,
                ctor_params.join(", ")
            ));
        }

        // Special members (Rule of 5)
        if s.is_copy {
            out.push_str(&format!("    {}(const {}&) = default;\n", sname, sname));
            out.push_str(&format!("    {}({}&&) = default;\n", sname, sname));
            out.push_str(&format!(
                "    {}& operator=(const {}&) = default;\n",
                sname, sname
            ));
            out.push_str(&format!(
                "    {}& operator=({}&&) = default;\n",
                sname, sname
            ));
        } else {
            out.push_str(&format!("    {}(const {}&) = delete;\n", sname, sname));
            out.push_str(&format!("    {}({}&&) = default;\n", sname, sname));
            out.push_str(&format!(
                "    {}& operator=(const {}&) = delete;\n",
                sname, sname
            ));
            out.push_str(&format!(
                "    {}& operator=({}&&) = default;\n",
                sname, sname
            ));
        }

        // Destructor
        if let Some(dtor) = &s.destroy {
            if is_template {
                out.push_str(&format!("    ~{}() {{\n", sname));
                self.current_struct = Some(s.name.clone());
                self.locals.push(HashMap::new());
                out.push_str(&self.emit_stmts(&dtor.stmts, 2));
                self.locals.clear();
                self.current_struct = None;
                out.push_str("    }\n");
            } else {
                out.push_str(&format!("    ~{}();\n", sname));
            }
        }

        // Methods
        for m in &sd.methods {
            let sig = self.emit_fn_sig(m, Some(&s.name), false);
            if is_template || m.is_inline || !m.type_params.is_empty() {
                out.push_str("    ");
                if m.is_inline && !is_template {
                    out.push_str("inline ");
                }
                if !m.type_params.is_empty() {
                    out.push_str(&Self::template_header(&m.type_params));
                    out.push_str("    ");
                }
                out.push_str(&format!("{} {{\n", sig));
                if m.is_realtime {
                    out.push_str("        CB_RTGuard _cb_rt_guard;\n");
                }
                self.current_struct = Some(s.name.clone());
                self.current_ret = m.ret_ty.clone();
                self.push_fn_locals(m);
                out.push_str(&self.emit_stmts(&m.body.stmts, 2));
                self.locals.clear();
                self.current_ret = None;
                self.current_struct = None;
                out.push_str("    }\n");
            } else {
                out.push_str(&format!("    {};\n", sig));
            }
        }

        out.push_str("};\n");
        out
    }

    pub(super) fn emit_struct_cpp(&mut self, sd: &StructDef) -> String {
        let s = &sd.decl;
        let sname = Self::escape_ident(&s.name);
        let mut out = String::new();

        let (parent_fields, own_fields) = self.all_fields(&s.name);
        let mut all_ctor_fields = parent_fields.clone();
        all_ctor_fields.extend(own_fields.clone());
        let ctor_params: Vec<String> = all_ctor_fields
            .iter()
            .map(|f| format!("{} {}", self.emit_type(&f.ty), Self::escape_ident(&f.name)))
            .collect();
        let mut inits: Vec<String> = Vec::new();
        if let Some(parent) = &s.super_name {
            let pargs: Vec<String> = parent_fields
                .iter()
                .map(|f| {
                    let nm = Self::escape_ident(&f.name);
                    let fty = self.emit_type(&f.ty);
                    format!("static_cast<{}&&>({})", fty, nm)
                })
                .collect();
            inits.push(format!("{}({})", Self::escape_ident(parent), pargs.join(", ")));
        }
        for f in &own_fields {
            let nm = Self::escape_ident(&f.name);
            let fty = self.emit_type(&f.ty);
            inits.push(format!("{}(static_cast<{}&&>({}))", nm, fty, nm));
        }
        if inits.is_empty() {
            out.push_str(&format!(
                "\n{}::{}({}) {{}}\n",
                sname,
                sname,
                ctor_params.join(", ")
            ));
        } else {
            out.push_str(&format!(
                "\n{}::{}({}) : {} {{}}\n",
                sname,
                sname,
                ctor_params.join(", "),
                inits.join(", ")
            ));
        }

        if let Some(dtor) = &s.destroy {
            out.push_str(&format!("\n{}::~{}() {{\n", sname, sname));
            self.current_struct = Some(s.name.clone());
            self.locals.push(HashMap::new());
            out.push_str(&self.emit_stmts(&dtor.stmts, 1));
            self.locals.clear();
            self.current_struct = None;
            out.push_str("}\n");
        }

        for m in &sd.methods {
            if m.is_inline || !m.type_params.is_empty() {
                continue;
            }
            let ret = match &m.ret_ty {
                Some(r) => self.emit_type(r),
                None => "void".into(),
            };
            let (params_str, is_const) = self.emit_method_params(m, false);
            let const_kw = if is_const { " const" } else { "" };
            out.push_str(&format!(
                "\n{} {}::{}({}){} {{\n",
                ret,
                sname,
                Self::escape_ident(&m.name),
                params_str,
                const_kw
            ));
            self.current_struct = Some(s.name.clone());
            self.current_ret = m.ret_ty.clone();
            if m.is_realtime {
                out.push_str("    CB_RTGuard _cb_rt_guard;\n");
            }
            self.push_fn_locals(m);
            out.push_str(&self.emit_stmts(&m.body.stmts, 1));
            self.locals.clear();
            self.current_ret = None;
            self.current_struct = None;
            out.push_str("}\n");
        }

        out
    }


    pub(super) fn emit_method_params(&mut self, f: &FnDecl, in_header: bool) -> (String, bool) {
        let mut is_const = false;
        let mut params = Vec::new();
        for p in &f.params {
            let def_suffix = if in_header {
                if let Some(d) = &p.default_val {
                    format!(" = {}", self.emit_expr(d, p.ty.as_ref()))
                } else {
                    String::new()
                }
            } else {
                String::new()
            };
            match p.kind {
                ParamKind::SelfRef => is_const = true,
                ParamKind::SelfMut => is_const = false,
                ParamKind::Value => {
                    let tr = p.ty.as_ref().unwrap();
                    let ty = self.emit_type(tr);
                    let nm = Self::escape_ident(&p.name);
                    if self.is_primitive_param(tr) {
                        params.push(format!("{} {}{}", ty, nm, def_suffix));
                    } else {
                        params.push(format!("const {}& {}{}", ty, nm, def_suffix));
                    }
                }
                ParamKind::Brw => {
                    params.push(format!(
                        "const {}& {}{}",
                        self.emit_type(p.ty.as_ref().unwrap()),
                        Self::escape_ident(&p.name),
                        def_suffix
                    ));
                }
                ParamKind::Mut => {
                    params.push(format!(
                        "{}& {}{}",
                        self.emit_type(p.ty.as_ref().unwrap()),
                        Self::escape_ident(&p.name),
                        def_suffix
                    ));
                }
            }
        }
        (params.join(", "), is_const)
    }

    pub(super) fn emit_fn_sig(&mut self, f: &FnDecl, owner: Option<&str>, in_header: bool) -> String {
        let ret = match &f.ret_ty {
            Some(r) => self.emit_type(r),
            None => "void".into(),
        };
        let (params_str, is_const) = self.emit_method_params(f, in_header);
        let const_kw = if owner.is_some() && is_const {
            " const"
        } else {
            ""
        };
        format!(
            "{} {}({}){}",
            ret,
            Self::escape_ident(&f.name),
            params_str,
            const_kw
        )
    }

}
