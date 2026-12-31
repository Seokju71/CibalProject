use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::check::types::Ty;

mod expr;
mod header;
mod stmt;
mod types;

pub struct Generated {
    pub header: String,
    pub source: String,
}

#[derive(Debug, Clone)]
struct StructDef {
    decl: StructDecl,
    methods: Vec<FnDecl>,
}

pub struct Codegen {
    stem: String,
    structs: HashMap<String, StructDef>,
    enums: HashSet<String>,
    payload_enums: HashSet<String>,
    enum_payload_refs: HashMap<(String, String), TypeRef>,
    fn_rets: HashMap<String, TypeRef>,
    fn_params: HashMap<String, Vec<TypeRef>>,
    fn_param_names: HashMap<String, Vec<String>>,
    method_param_names: HashMap<(String, String), Vec<String>>,
    method_rets: HashMap<(String, String), TypeRef>,
    extern_fns: HashSet<String>,
    extern_fn_param_kinds: HashMap<String, Vec<ParamKind>>,
    extern_types: HashSet<String>,
    extern_structs: HashSet<String>,
    fn_aliases: HashMap<String, String>,
    consts: HashMap<String, TypeRef>,
    uses_int: bool,
    uses_optional: bool,
    uses_result: bool,
    uses_array: bool,
    uses_defer: bool,
    uses_pow_i: bool,
    uses_pow_f: bool,
    uses_str_ops: bool,
    uses_string: bool,
    uses_vec: bool,
    uses_box: bool,
    uses_hashmap: bool,
    uses_span: bool,
    uses_tuple: bool,
    uses_stdio: bool,
    uses_realtime: bool,
    test_mode: bool,
    defer_id: usize,
    wrap_namespace: Option<String>,
    imported_mods: HashMap<String, String>,
    /// Stack of local variable -> C++ type string (for `mov` / `some` / `ok` / `err` / `if let`)
    locals: Vec<HashMap<String, LocalInfo>>,
    current_struct: Option<String>,
    current_ret: Option<TypeRef>,
    /// Authoritative expression types produced by TypeChecker (keyed by Expr::id).
    expr_types: HashMap<u32, TypeRef>,
}

#[derive(Debug, Clone)]
struct LocalInfo {
    cpp_ty: String,
    ty_ref: Option<TypeRef>,
}

impl Codegen {
    pub fn new(stem: &str) -> Self {
        Self {
            stem: stem.to_string(),
            structs: HashMap::new(),
            enums: HashSet::new(),
            payload_enums: HashSet::new(),
            enum_payload_refs: HashMap::new(),
            fn_rets: HashMap::new(),
            fn_params: HashMap::new(),
            fn_param_names: HashMap::new(),
            method_param_names: HashMap::new(),
            method_rets: HashMap::new(),
            extern_fns: HashSet::new(),
            extern_fn_param_kinds: HashMap::new(),
            extern_types: HashSet::new(),
            extern_structs: HashSet::new(),
            fn_aliases: HashMap::new(),
            consts: HashMap::new(),
            uses_int: false,
            uses_optional: false,
            uses_result: false,
            uses_array: false,
            uses_defer: false,
            uses_pow_i: false,
            uses_pow_f: false,
            uses_str_ops: false,
            uses_string: false,
            uses_vec: false,
            uses_box: false,
            uses_hashmap: false,
            uses_span: false,
            uses_tuple: false,
            uses_stdio: false,
            uses_realtime: false,
            test_mode: false,
            defer_id: 0,
            wrap_namespace: None,
            imported_mods: HashMap::new(),
            locals: Vec::new(),
            current_struct: None,
            current_ret: None,
            expr_types: HashMap::new(),
        }
    }

    pub fn set_expr_types(&mut self, types: HashMap<u32, TypeRef>) {
        self.expr_types = types;
    }

    pub fn set_namespace(&mut self, ns: Option<String>) {
        self.wrap_namespace = ns;
    }

    pub fn set_test_mode(&mut self, enabled: bool) {
        self.test_mode = enabled;
    }

    pub fn set_imported_fn_rets(&mut self, rets: HashMap<String, TypeRef>) {
        for (k, v) in rets {
            self.fn_rets.insert(k, v);
        }
    }

    pub fn set_imported_param_names(
        &mut self,
        fns: HashMap<String, Vec<String>>,
        methods: HashMap<(String, String), Vec<String>>,
    ) {
        for (k, v) in fns {
            self.fn_param_names.insert(k, v);
        }
        for (k, v) in methods {
            self.method_param_names.insert(k, v);
        }
    }

    pub fn set_imported_structs(&mut self, structs: Vec<StructDecl>) {
        for s in structs {
            self.structs.insert(
                s.name.clone(),
                StructDef {
                    decl: s,
                    methods: Vec::new(),
                },
            );
        }
    }

    pub fn set_imported_method_rets(&mut self, rets: HashMap<(String, String), TypeRef>) {
        for (k, v) in rets {
            self.method_rets.insert(k, v);
        }
    }

    fn mod_leaf(name: &str) -> &str {
        name.rsplit('/').next().unwrap_or(name)
    }

    pub fn escape_ident(name: &str) -> String {
        const RESERVED: &[&str] = &[
            "alignas", "alignof", "and", "and_eq", "asm", "auto", "bitand", "bitor", "bool",
            "break", "case", "catch", "char", "class", "compl", "const", "constexpr",
            "const_cast", "continue", "decltype", "default", "delete", "do", "double",
            "dynamic_cast", "else", "enum", "explicit", "export", "extern", "false", "float",
            "for", "friend", "goto", "if", "inline", "int", "long", "mutable", "namespace",
            "new", "noexcept", "not", "not_eq", "nullptr", "operator", "or", "or_eq", "private",
            "protected", "public", "register", "reinterpret_cast", "return", "short", "signed",
            "sizeof", "static", "static_assert", "static_cast", "struct", "switch", "template",
            "this", "throw", "true", "try", "typedef", "typeid", "typename", "union", "unsigned",
            "using", "virtual", "void", "volatile", "while", "xor", "xor_eq", "Optional",
            "Result", "ErrTag", "Array", "CB_Defer", "cb_make_defer", "cb_pow_i",
            "cb_oom", "cb_set_oom_handler", "cb_str_eq", "cb_str_len",
            "CB_OomHandler",
        ];
        if RESERVED.contains(&name) || name.starts_with("__") || (name.starts_with('_') && name.chars().nth(1).map(|c| c.is_ascii_uppercase()).unwrap_or(false)) {
            format!("CB_{}", name)
        } else {
            name.to_string()
        }
    }

    fn scan_uses(&mut self, prog: &Program) {
        for item in &prog.items {
            match item {
                Item::Const(c) => {
                    self.scan_type(&c.ty);
                    self.scan_expr(&c.value);
                }
                Item::Struct(s) => {
                    for f in &s.fields {
                        self.scan_type(&f.ty);
                        if let Some(d) = &f.default {
                            self.scan_expr(d);
                        }
                    }
                    if let Some(d) = &s.destroy {
                        self.scan_block(d);
                    }
                }
                Item::Impl(imp) => {
                    for a in &imp.target_args {
                        self.scan_type(a);
                    }
                    for m in &imp.methods {
                        self.scan_fn(m);
                    }
                }
                Item::Fn(f) => self.scan_fn(f),
                Item::Test { body, .. } if self.test_mode => {
                    self.uses_stdio = true;
                    self.scan_block(body);
                }
                _ => {}
            }
        }
    }

    fn scan_fn(&mut self, f: &FnDecl) {
        if f.is_realtime {
            self.uses_realtime = true;
        }
        for p in &f.params {
            if let Some(t) = &p.ty {
                self.scan_type(t);
            }
        }
        if let Some(r) = &f.ret_ty {
            self.scan_type(r);
        }
        self.scan_block(&f.body);
    }

    fn scan_type(&mut self, tr: &TypeRef) {
        if tr.optional {
            self.uses_optional = true;
        }
        match &tr.kind {
            TypeKind::Array { elem, .. } => {
                self.uses_array = true;
                self.uses_span = true;
                self.scan_type(elem);
            }
            TypeKind::Tuple(elems) => {
                self.uses_tuple = true;
                for e in elems {
                    self.scan_type(e);
                }
            }
            TypeKind::Named { name, args } => {
                match name.as_str() {
                    "i8" | "i16" | "i32" | "i64" | "isize" | "u8" | "u16" | "u32" | "u64"
                    | "usize" => self.uses_int = true,
                    "Result" => self.uses_result = true,
                    "str" => self.uses_str_ops = true,
                    "String" | "AllocErr" => {
                        self.uses_string = true;
                        self.uses_str_ops = true;
                        self.uses_result = true;
                        self.uses_int = true;
                    }
                    "Vec" => {
                        self.uses_vec = true;
                        self.uses_span = true;
                        self.uses_string = true;
                        self.uses_optional = true;
                        self.uses_result = true;
                        self.uses_int = true;
                    }
                    "Box" => {
                        self.uses_box = true;
                        self.uses_string = true;
                        self.uses_int = true;
                    }
                    "HashMap" => {
                        self.uses_hashmap = true;
                        self.uses_string = true;
                        self.uses_str_ops = true;
                        self.uses_optional = true;
                        self.uses_int = true;
                    }
                    "Span" => {
                        self.uses_span = true;
                        self.uses_int = true;
                    }
                    _ => {}
                }
                for a in args {
                    self.scan_type(a);
                }
            }
        }
    }

    fn scan_block(&mut self, b: &Block) {
        for s in &b.stmts {
            match s {
                Stmt::Let { ty, init, .. } => {
                    if let Some(t) = ty {
                        self.scan_type(t);
                    }
                    self.scan_expr(init);
                }
                Stmt::LetTuple { init, .. } => {
                    self.uses_tuple = true;
                    self.scan_expr(init);
                }
            Stmt::LetOrElse { ty, value, diverge, .. } => {
                    if let Some(t) = ty {
                        self.scan_type(t);
                    }
                    self.scan_expr(value);
                    if let Stmt::Return { value: Some(rv), .. } = diverge.as_ref() {
                        self.scan_expr(rv);
                    }
                }
                Stmt::LetElseErr { ty, value, body, .. } => {
                    if let Some(t) = ty {
                        self.scan_type(t);
                    }
                    self.scan_expr(value);
                    self.scan_block(body);
                }
                Stmt::Borrow { init, .. } => self.scan_expr(init),
                Stmt::Assign { target, value, .. } => {
                    self.scan_expr(target);
                    self.scan_expr(value);
                }
                Stmt::Expr(e) => self.scan_expr(e),
                Stmt::Return { value, .. } => {
                    if let Some(e) = value {
                        self.scan_expr(e);
                    }
                }
                Stmt::If {
                    cond,
                    then_block,
                    else_block,
                    ..
                } => {
                    self.scan_expr(cond);
                    self.scan_block(then_block);
                    if let Some(eb) = else_block {
                        self.scan_block(eb);
                    }
                }
                Stmt::IfLet {
                    kind, value, body, ..
                } => {
                    match kind {
                        IfLetKind::Optional => self.uses_optional = true,
                        IfLetKind::Ok | IfLetKind::Err => self.uses_result = true,
                    }
                    self.scan_expr(value);
                    self.scan_block(body);
                }
                Stmt::While { cond, body, .. } => {
                    self.scan_expr(cond);
                    self.scan_block(body);
                }
                Stmt::For {
                    start, end, body, ..
                } => {
                    self.uses_int = true;
                    self.scan_expr(start);
                    self.scan_expr(end);
                    self.scan_block(body);
                }
                Stmt::ForEach { iter, body, .. } => {
                    self.uses_int = true;
                    self.scan_expr(iter);
                    self.scan_block(body);
                }
                Stmt::Defer { body, .. } => {
                    self.uses_defer = true;
                    self.scan_block(body);
                }
                Stmt::Match { value, arms, .. } => {
                    self.scan_expr(value);
                    for arm in arms {
                        self.scan_block(&arm.body);
                    }
                }
                Stmt::Block(b) => {
                    self.scan_block(b);
                }
                Stmt::Break(_) | Stmt::Continue(_) | Stmt::Raw(_) => {}
            }
        }
    }

    fn scan_expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Int(_) => self.uses_int = true,
            ExprKind::Str(_) => self.uses_str_ops = true,
            ExprKind::FStr(parts) => {
                self.uses_string = true;
                self.uses_str_ops = true;
                self.uses_result = true;
                self.uses_int = true;
                self.uses_stdio = true;
                for p in parts {
                    if let InterpPart::Expr(e) = p {
                        self.scan_expr(e);
                    }
                }
            }
            ExprKind::Ident(n) if n == "String" || n == "AllocErr" => {
                self.uses_string = true;
                self.uses_str_ops = true;
                self.uses_result = true;
                self.uses_int = true;
            }
            ExprKind::Unary { op, expr } => {
                match op {
                    UnOp::Some => self.uses_optional = true,
                    UnOp::Ok | UnOp::Err => self.uses_result = true,
                    _ => {}
                }
                self.scan_expr(expr);
            }
            ExprKind::Nil => {}
            ExprKind::Binary { op, lhs, rhs } => {
                if *op == BinOp::Pow {
                    if matches!(lhs.kind, ExprKind::Float(_)) || matches!(rhs.kind, ExprKind::Float(_)) {
                        self.uses_pow_f = true;
                    } else {
                        self.uses_pow_i = true;
                    }
                }
                self.scan_expr(lhs);
                self.scan_expr(rhs);
            }
            ExprKind::OrElse { lhs, rhs } => {
                self.scan_expr(lhs);
                self.scan_expr(rhs);
            }
            ExprKind::InRange { value, start, end } => {
                self.scan_expr(value);
                self.scan_expr(start);
                self.scan_expr(end);
            }
            ExprKind::Match { value, arms } => {
                self.scan_expr(value);
                for arm in arms {
                    self.scan_expr(&arm.value);
                }
            }
            ExprKind::Cast { expr, ty } => {
                self.scan_expr(expr);
                self.scan_type(ty);
            }
            ExprKind::Call { callee, args, .. } => {
                if let ExprKind::Ident(n) = &callee.kind {
                    if n == "print" || n == "println" {
                        self.uses_stdio = true;
                        for a in args {
                            match &a.kind {
                                ExprKind::FStr(parts) => {
                                    for p in parts {
                                        if let InterpPart::Expr(e) = p {
                                            self.scan_expr(e);
                                        }
                                    }
                                }
                                _ => self.scan_expr(a),
                            }
                        }
                        return;
                    }
                }
                self.scan_expr(callee);
                for a in args {
                    self.scan_expr(a);
                }
            }
            ExprKind::SuperCall { args, .. } => {
                for a in args {
                    self.scan_expr(a);
                }
            }
            ExprKind::Field { base, .. } => self.scan_expr(base),
            ExprKind::Index { base, index } => {
                self.scan_expr(base);
                self.scan_expr(index);
            }
            ExprKind::ObjLit {
                type_args, fields, ..
            } => {
                for a in type_args {
                    self.scan_type(a);
                }
                for f in fields {
                    self.scan_expr(&f.value);
                }
            }
            ExprKind::ArrayLit(elems) => {
                self.uses_array = true;
                for el in elems {
                    self.scan_expr(el);
                }
            }
            ExprKind::Tuple(elems) => {
                self.uses_tuple = true;
                for el in elems {
                    self.scan_expr(el);
                }
            }
            ExprKind::Lambda {
                params,
                ret_ty,
                expr_body,
                block_body,
            } => {
                for p in params {
                    if let Some(t) = &p.ty {
                        self.scan_type(t);
                    }
                }
                if let Some(r) = ret_ty {
                    self.scan_type(r);
                }
                if let Some(e) = expr_body {
                    self.scan_expr(e);
                }
                if let Some(b) = block_body {
                    self.scan_block(b);
                }
            }
            ExprKind::RawExpr(r) => {
                if let Some(t) = &r.ret_ty {
                    self.scan_type(t);
                }
            }
            _ => {}
        }
    }

    pub fn generate(&mut self, prog: &Program) -> Generated {
        self.scan_uses(prog);

        // Collect definitions
        let mut struct_order: Vec<String> = Vec::new();
        for item in &prog.items {
            match item {
                Item::Struct(s) => {
                    struct_order.push(s.name.clone());
                    self.structs.insert(
                        s.name.clone(),
                        StructDef {
                            decl: s.clone(),
                            methods: Vec::new(),
                        },
                    );
                }
                Item::Enum(e) => {
                    self.enums.insert(e.name.clone());
                    let has_payload = e.variants.iter().any(|v| v.payload.is_some());
                    if has_payload {
                        self.payload_enums.insert(e.name.clone());
                        for v in &e.variants {
                            if let Some(pty) = &v.payload {
                                self.enum_payload_refs
                                    .insert((e.name.clone(), v.name.clone()), pty.clone());
                            }
                        }
                    }
                }
                Item::Const(c) => {
                    self.consts.insert(c.name.clone(), c.ty.clone());
                }
                Item::ExternType { name, .. } => {
                    self.extern_types.insert(name.clone());
                }
                Item::ExternStruct { name, fields, span } => {
                    self.extern_structs.insert(name.clone());
                    self.structs.insert(
                        name.clone(),
                        StructDef {
                            decl: StructDecl {
                                is_pub: true,
                                is_copy: true,
                                name: name.clone(),
                                type_params: Vec::new(),
                                where_bounds: Vec::new(),
                                super_name: None,
                                fields: fields.clone(),
                                destroy: None,
                                span: *span,
                            },
                            methods: Vec::new(),
                        },
                    );
                }
                Item::ExternFn(ef) => {
                    self.extern_fns.insert(ef.name.clone());
                    self.extern_fn_param_kinds
                        .insert(ef.name.clone(), ef.params.iter().map(|p| p.kind).collect());
                    self.fn_param_names
                        .insert(ef.name.clone(), ef.params.iter().map(|p| p.name.clone()).collect());
                    if let Some(r) = &ef.ret_ty {
                        self.fn_rets.insert(ef.name.clone(), r.clone());
                    }
                    let ps: Vec<TypeRef> = ef.params.iter().filter_map(|p| p.ty.clone()).collect();
                    self.fn_params.insert(ef.name.clone(), ps);
                }
                Item::Fn(f) => {
                    if let Some(r) = &f.ret_ty {
                        self.fn_rets.insert(f.name.clone(), r.clone());
                    }
                    let ps: Vec<TypeRef> = f.params.iter().filter_map(|p| p.ty.clone()).collect();
                    self.fn_params.insert(f.name.clone(), ps);
                    self.fn_param_names
                        .insert(f.name.clone(), f.params.iter().map(|p| p.name.clone()).collect());
                }
                _ => {}
            }
        }
        for item in &prog.items {
            if let Item::Impl(imp) = item {
                for m in &imp.methods {
                    let pnames: Vec<String> = m
                        .params
                        .iter()
                        .filter(|p| !matches!(p.kind, ParamKind::SelfRef | ParamKind::SelfMut))
                        .map(|p| p.name.clone())
                        .collect();
                    self.method_param_names
                        .insert((imp.target_name.clone(), m.name.clone()), pnames);
                    if let Some(rt) = &m.ret_ty {
                        self.method_rets
                            .insert((imp.target_name.clone(), m.name.clone()), rt.clone());
                    }
                }
                if let Some(sd) = self.structs.get_mut(&imp.target_name) {
                    sd.methods.extend(imp.methods.clone());
                }
            }
        }

        let guard = format!(
            "CB_{}_H",
            self.stem
                .to_ascii_uppercase()
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                .collect::<String>()
        );

        let mut h = String::new();
        h.push_str(&format!("#ifndef {}\n#define {}\n\n", guard, guard));

        // Imports
        for item in &prog.items {
            if let Item::Import {
                name, alias, items, ..
            } = item
            {
                h.push_str(&format!("#include \"{}.h\"\n", name));
                let leaf = Self::mod_leaf(name);
                let cpp_ns = format!("cb_mod_{}", Self::escape_ident(leaf));
                if let Some(a) = alias {
                    self.imported_mods.insert(a.clone(), cpp_ns);
                } else if items.is_empty() {
                    self.imported_mods.insert(leaf.to_string(), cpp_ns);
                }
            }
        }

        if self.uses_optional || self.uses_result {
            h.push_str("#include <new>\n");
        }
        if self.uses_pow_f {
            h.push_str("#include <cmath>\n");
        }
        if self.uses_str_ops || self.uses_string {
            h.push_str("#include <string.h>\n");
        }
        if self.uses_string {
            h.push_str("#include <stdlib.h>\n#include <stdio.h>\n");
        } else if self.uses_stdio {
            h.push_str("#include <stdio.h>\n");
        }
        if self.uses_int {
            h.push_str(
                "#include <stdint.h>\n\n\
                 static_assert(sizeof(int32_t) == 4, \"i32 must be 4 bytes\");\n\
                 static_assert(sizeof(int64_t) == 8, \"i64 must be 8 bytes\");\n\
                 static_assert(sizeof(char) == 1, \"char must be 1 byte\");\n",
            );
        }
        if self.uses_span || self.uses_array || self.uses_vec {
            h.push_str("\n#ifndef CB_RT_BOUNDS\n#define CB_RT_BOUNDS\n");
            h.push_str(
                "#if !defined(NDEBUG) || defined(CB_BOUNDSCHECK)\n\
                 #include <stdio.h>\n\
                 #include <stdlib.h>\n\
                 inline void cb_bounds_check(unsigned long i, unsigned long len) {\n\
                     if (i >= len) {\n\
                         fprintf(stderr, \"cibal fatal: index out of bounds (%lu >= %lu)\\n\", i, len);\n\
                         abort();\n\
                     }\n\
                 }\n\
                 #else\n\
                 inline void cb_bounds_check(unsigned long, unsigned long) {}\n\
                 #endif\n#endif\n",
            );
            h.push_str("\n#ifndef CB_RT_SPAN\n#define CB_RT_SPAN\n");
            h.push_str(
                "template<typename T>\n\
                 struct Span {\n\
                     T* ptr;\n\
                     uintptr_t len_val;\n\
                     Span() : ptr(nullptr), len_val(0UL) {}\n\
                     Span(T* p, uintptr_t n) : ptr(p), len_val(n) {}\n\
                     uintptr_t len() const { return len_val; }\n\
                     bool is_empty() const { return len_val == 0UL; }\n\
                     T& operator[](uintptr_t i) { cb_bounds_check(i, len_val); return ptr[i]; }\n\
                     const T& operator[](uintptr_t i) const { cb_bounds_check(i, len_val); return ptr[i]; }\n\
                     Span<T> slice(uintptr_t start, uintptr_t end) const {\n\
                         if (start > end || end > len_val) { cb_bounds_check(end, len_val); return Span<T>(); }\n\
                         return Span<T>(ptr + start, end - start);\n\
                     }\n\
                 };\n#endif\n",
            );
        }
        if self.uses_tuple {
            h.push_str("\n#ifndef CB_RT_TUPLE\n#define CB_RT_TUPLE\n");
            h.push_str(
                "template<typename A, typename B>\n\
                 struct CB_Tuple2 { A v0; B v1; };\n\
                 template<typename A, typename B, typename C>\n\
                 struct CB_Tuple3 { A v0; B v1; C v2; };\n\
                 template<typename A, typename B>\n\
                 inline CB_Tuple2<A, B> cb_make_tuple(const A& a, const B& b) { return CB_Tuple2<A, B>{a, b}; }\n\
                 template<typename A, typename B, typename C>\n\
                 inline CB_Tuple3<A, B, C> cb_make_tuple(const A& a, const B& b, const C& c) { return CB_Tuple3<A, B, C>{a, b, c}; }\n#endif\n",
            );
        }
        if self.uses_array {
            h.push_str("\n#ifndef CB_RT_ARRAY\n#define CB_RT_ARRAY\n");
            h.push_str(
                "template<typename T, unsigned long N>\n\
                 struct Array {\n\
                     T data[N];\n\
                     unsigned long len() const { return N; }\n\
                     Span<T> as_span() { return Span<T>(data, N); }\n\
                     T& operator[](unsigned long i) { cb_bounds_check(i, N); return data[i]; }\n\
                     const T& operator[](unsigned long i) const { cb_bounds_check(i, N); return data[i]; }\n\
                 };\n#endif\n",
            );
        }
        if self.uses_optional {
            h.push_str("\n#ifndef CB_RT_OPTIONAL\n#define CB_RT_OPTIONAL\n");
            h.push_str(
                "template<typename T>\n\
                 struct Optional {\n\
                     bool has;\n\
                     union { T value; };\n\
                     Optional() : has(false) {}\n\
                     explicit Optional(const T& v) : has(true) { ::new (&value) T(v); }\n\
                     explicit Optional(T&& v) : has(true) { ::new (&value) T(static_cast<T&&>(v)); }\n\
                     Optional(const Optional& o) : has(o.has) {\n\
                         if (has) { ::new (&value) T(o.value); }\n\
                     }\n\
                     Optional(Optional&& o) : has(o.has) {\n\
                         if (has) { ::new (&value) T(static_cast<T&&>(o.value)); }\n\
                     }\n\
                     Optional& operator=(const Optional& o) {\n\
                         if (this != &o) {\n\
                             if (has) { value.~T(); }\n\
                             has = o.has;\n\
                             if (has) { ::new (&value) T(o.value); }\n\
                         }\n\
                         return *this;\n\
                     }\n\
                     Optional& operator=(Optional&& o) {\n\
                         if (this != &o) {\n\
                             if (has) { value.~T(); }\n\
                             has = o.has;\n\
                             if (has) { ::new (&value) T(static_cast<T&&>(o.value)); }\n\
                         }\n\
                         return *this;\n\
                     }\n\
                     ~Optional() { if (has) { value.~T(); } }\n\
                 };\n#endif\n",
            );
        }
        if self.uses_result {
            h.push_str("\n#ifndef CB_RT_RESULT\n#define CB_RT_RESULT\n");
            h.push_str(
                "struct ErrTag {};\n\
                 template<typename T, typename E>\n\
                 struct Result {\n\
                     bool is_ok;\n\
                     union { T value; E error; };\n\
                     explicit Result(const T& v) : is_ok(true) { ::new (&value) T(v); }\n\
                     explicit Result(T&& v) : is_ok(true) { ::new (&value) T(static_cast<T&&>(v)); }\n\
                     Result(ErrTag, const E& e) : is_ok(false) { ::new (&error) E(e); }\n\
                     Result(ErrTag, E&& e) : is_ok(false) { ::new (&error) E(static_cast<E&&>(e)); }\n\
                     Result(const Result& o) : is_ok(o.is_ok) {\n\
                         if (is_ok) { ::new (&value) T(o.value); } else { ::new (&error) E(o.error); }\n\
                     }\n\
                     Result(Result&& o) : is_ok(o.is_ok) {\n\
                         if (is_ok) { ::new (&value) T(static_cast<T&&>(o.value)); } else { ::new (&error) E(static_cast<E&&>(o.error)); }\n\
                     }\n\
                     Result& operator=(const Result& o) {\n\
                         if (this != &o) {\n\
                             if (is_ok) { value.~T(); } else { error.~E(); }\n\
                             is_ok = o.is_ok;\n\
                             if (is_ok) { ::new (&value) T(o.value); } else { ::new (&error) E(o.error); }\n\
                         }\n\
                         return *this;\n\
                     }\n\
                     Result& operator=(Result&& o) {\n\
                         if (this != &o) {\n\
                             if (is_ok) { value.~T(); } else { error.~E(); }\n\
                             is_ok = o.is_ok;\n\
                             if (is_ok) { ::new (&value) T(static_cast<T&&>(o.value)); } else { ::new (&error) E(static_cast<E&&>(o.error)); }\n\
                         }\n\
                         return *this;\n\
                     }\n\
                     ~Result() { if (is_ok) { value.~T(); } else { error.~E(); } }\n\
                 };\n#endif\n",
            );
        }

        if self.uses_defer {
            h.push_str("\n#ifndef CB_RT_DEFER\n#define CB_RT_DEFER\n");
            h.push_str(
                "template<typename F>\n\
                 struct CB_Defer {\n\
                     F f;\n\
                     bool active;\n\
                     explicit CB_Defer(F fn) : f(fn), active(true) {}\n\
                     CB_Defer(CB_Defer&& o) : f(static_cast<F&&>(o.f)), active(o.active) { o.active = false; }\n\
                     ~CB_Defer() { if (active) { f(); } }\n\
                     CB_Defer(const CB_Defer&) = delete;\n\
                     CB_Defer& operator=(const CB_Defer&) = delete;\n\
                 };\n\
                 template<typename F>\n\
                 CB_Defer<F> cb_make_defer(F fn) { return CB_Defer<F>(fn); }\n#endif\n",
            );
        }

        if self.uses_pow_i {
            h.push_str("\n#ifndef CB_RT_POW_I\n#define CB_RT_POW_I\n");
            h.push_str(
                "template<typename T>\n\
                 inline T cb_pow_i(T base, T exp) {\n\
                     T res = static_cast<T>(1);\n\
                     while (exp > 0) {\n\
                         if (exp & 1) { res = static_cast<T>(res * base); }\n\
                         base = static_cast<T>(base * base);\n\
                         exp = static_cast<T>(exp >> 1);\n\
                     }\n\
                     return res;\n\
                 }\n#endif\n",
            );
        }

        if self.uses_str_ops || self.uses_string {
            h.push_str("\n#ifndef CB_RT_STR\n#define CB_RT_STR\n");
            h.push_str(
                "inline unsigned long cb_str_len(const char* s) { return s ? static_cast<unsigned long>(strlen(s)) : 0UL; }\n\
                 inline bool cb_str_eq(const char* a, const char* b) { return a == b || (a && b && strcmp(a, b) == 0); }\n#endif\n",
            );
        }
        if self.uses_string || self.uses_vec || self.uses_box || self.uses_hashmap || self.uses_realtime {
            h.push_str("\n#ifndef CB_RT_GUARD\n#define CB_RT_GUARD\n");
            h.push_str(
                "#ifndef NDEBUG\n\
                 #include <stdio.h>\n\
                 #include <stdlib.h>\n\
                 inline int& cb_rt_depth() { static thread_local int d = 0; return d; }\n\
                 struct CB_RTGuard { CB_RTGuard() { ++cb_rt_depth(); } ~CB_RTGuard() { --cb_rt_depth(); } };\n\
                 inline void cb_rt_check_alloc(const char* op) {\n\
                     if (cb_rt_depth() > 0) {\n\
                         fprintf(stderr, \"cibal fatal: heap allocation (%s) inside @realtime\\n\", op);\n\
                         abort();\n\
                     }\n\
                 }\n\
                 #else\n\
                 struct CB_RTGuard {};\n\
                 inline void cb_rt_check_alloc(const char*) {}\n\
                 #endif\n#endif\n",
            );
        }
        if self.uses_string {
            h.push_str("\n#ifndef CB_RT_STRING\n#define CB_RT_STRING\n");
            h.push_str(
                "enum class AllocErr { OutOfMemory = 1, Overflow = 2 };\n\
                 typedef void (*CB_OomHandler)(unsigned long bytes);\n\
                 inline void cb_default_oom(unsigned long bytes) {\n\
                     fprintf(stderr, \"cibal: out of memory (requested %lu bytes)\\n\", bytes);\n\
                     abort();\n\
                 }\n\
                 inline CB_OomHandler& cb_oom_handler_slot() {\n\
                     static CB_OomHandler handler = cb_default_oom;\n\
                     return handler;\n\
                 }\n\
                 inline void cb_set_oom_handler(CB_OomHandler h) {\n\
                     cb_oom_handler_slot() = h ? h : cb_default_oom;\n\
                 }\n\
                 inline void cb_oom(unsigned long bytes) {\n\
                     cb_oom_handler_slot()(bytes);\n\
                     abort();\n\
                 }\n\
                 struct String {\n\
                     char* ptr;\n\
                     unsigned long len_val;\n\
                     unsigned long cap_val;\n\
                     String() : ptr(nullptr), len_val(0UL), cap_val(0UL) {}\n\
                     String(const String&) = delete;\n\
                     String& operator=(const String&) = delete;\n\
                     String(String&& o) : ptr(o.ptr), len_val(o.len_val), cap_val(o.cap_val) {\n\
                         o.ptr = nullptr; o.len_val = 0UL; o.cap_val = 0UL;\n\
                     }\n\
                     String& operator=(String&& o) {\n\
                         if (this != &o) {\n\
                             if (ptr) { free(ptr); }\n\
                             ptr = o.ptr; len_val = o.len_val; cap_val = o.cap_val;\n\
                             o.ptr = nullptr; o.len_val = 0UL; o.cap_val = 0UL;\n\
                         }\n\
                         return *this;\n\
                     }\n\
                     ~String() { if (ptr) { free(ptr); } }\n\
                     unsigned long len() const { return len_val; }\n\
                     unsigned long cap() const { return cap_val; }\n\
                     bool is_empty() const { return len_val == 0UL; }\n\
                     const char* as_str() const { return ptr ? ptr : \"\"; }\n\
                     void clear() { len_val = 0UL; if (ptr) { ptr[0] = '\\0'; } }\n\
                     bool reserve_extra(unsigned long extra) {\n\
                         cb_rt_check_alloc(\"String::reserve\");\n\
                         unsigned long need = len_val + extra + 1UL;\n\
                         if (need < len_val) { return false; }\n\
                         if (need <= cap_val) { return true; }\n\
                         unsigned long new_cap = cap_val ? cap_val * 2UL : 16UL;\n\
                         if (new_cap < need) { new_cap = need; }\n\
                         char* next = static_cast<char*>(realloc(ptr, new_cap));\n\
                         if (!next) { return false; }\n\
                         ptr = next;\n\
                         cap_val = new_cap;\n\
                         return true;\n\
                     }\n\
                     Result<bool, AllocErr> try_push_str(const char* s) {\n\
                         unsigned long slen = cb_str_len(s);\n\
                         if (slen == 0UL) { return Result<bool, AllocErr>(true); }\n\
                         if (!reserve_extra(slen)) { return Result<bool, AllocErr>(ErrTag(), AllocErr::OutOfMemory); }\n\
                         memcpy(ptr + len_val, s, slen);\n\
                         len_val += slen;\n\
                         ptr[len_val] = '\\0';\n\
                         return Result<bool, AllocErr>(true);\n\
                     }\n\
                     void push_str(const char* s) {\n\
                         unsigned long slen = cb_str_len(s);\n\
                         if (slen == 0UL) { return; }\n\
                         if (!reserve_extra(slen)) { cb_oom(len_val + slen + 1UL); }\n\
                         memcpy(ptr + len_val, s, slen);\n\
                         len_val += slen;\n\
                         ptr[len_val] = '\\0';\n\
                     }\n\
                     void push_char(char c) {\n\
                         if (!reserve_extra(1UL)) { cb_oom(len_val + 2UL); }\n\
                         ptr[len_val++] = c;\n\
                         ptr[len_val] = '\\0';\n\
                     }\n\
                     static Result<String, AllocErr> try_from(const char* s) {\n\
                         String out;\n\
                         unsigned long slen = cb_str_len(s);\n\
                         if (slen > 0UL) {\n\
                             if (!out.reserve_extra(slen)) {\n\
                                 return Result<String, AllocErr>(ErrTag(), AllocErr::OutOfMemory);\n\
                             }\n\
                             memcpy(out.ptr, s, slen);\n\
                             out.len_val = slen;\n\
                             out.ptr[slen] = '\\0';\n\
                         }\n\
                         return Result<String, AllocErr>(static_cast<String&&>(out));\n\
                     }\n\
                     static String from(const char* s) {\n\
                         String out;\n\
                         unsigned long slen = cb_str_len(s);\n\
                         if (slen > 0UL) {\n\
                             if (!out.reserve_extra(slen)) { cb_oom(slen + 1UL); }\n\
                             memcpy(out.ptr, s, slen);\n\
                             out.len_val = slen;\n\
                             out.ptr[slen] = '\\0';\n\
                         }\n\
                         return out;\n\
                     }\n\
                     bool operator==(const String& o) const { return cb_str_eq(as_str(), o.as_str()); }\n\
                     bool operator!=(const String& o) const { return !cb_str_eq(as_str(), o.as_str()); }\n\
                 };\n#endif\n",
            );
        }
        if self.uses_vec {
            h.push_str("\n#ifndef CB_RT_BOUNDS\n#define CB_RT_BOUNDS\n");
            h.push_str(
                "#if !defined(NDEBUG) || defined(CB_BOUNDSCHECK)\n\
                 #include <stdio.h>\n\
                 #include <stdlib.h>\n\
                 inline void cb_bounds_check(unsigned long i, unsigned long len) {\n\
                     if (i >= len) {\n\
                         fprintf(stderr, \"cibal fatal: index out of bounds (%lu >= %lu)\\n\", i, len);\n\
                         abort();\n\
                     }\n\
                 }\n\
                 #else\n\
                 inline void cb_bounds_check(unsigned long, unsigned long) {}\n\
                 #endif\n#endif\n",
            );
            h.push_str("\n#ifndef CB_RT_VEC\n#define CB_RT_VEC\n");
            h.push_str(
                "template<typename T>\n\
                 struct Vec {\n\
                     T* ptr;\n\
                     unsigned long len_val;\n\
                     unsigned long cap_val;\n\
                     Vec() : ptr(nullptr), len_val(0UL), cap_val(0UL) {}\n\
                     Vec(const Vec&) = delete;\n\
                     Vec& operator=(const Vec&) = delete;\n\
                     Vec(Vec&& o) : ptr(o.ptr), len_val(o.len_val), cap_val(o.cap_val) {\n\
                         o.ptr = nullptr; o.len_val = 0UL; o.cap_val = 0UL;\n\
                     }\n\
                     Vec& operator=(Vec&& o) {\n\
                         if (this != &o) {\n\
                             clear();\n\
                             if (ptr) { free(ptr); }\n\
                             ptr = o.ptr; len_val = o.len_val; cap_val = o.cap_val;\n\
                             o.ptr = nullptr; o.len_val = 0UL; o.cap_val = 0UL;\n\
                         }\n\
                         return *this;\n\
                     }\n\
                     ~Vec() {\n\
                         clear();\n\
                         if (ptr) { free(ptr); }\n\
                     }\n\
                     unsigned long len() const { return len_val; }\n\
                     unsigned long cap() const { return cap_val; }\n\
                     bool is_empty() const { return len_val == 0UL; }\n\
                     void clear() {\n\
                         for (unsigned long i = 0UL; i < len_val; ++i) { ptr[i].~T(); }\n\
                         len_val = 0UL;\n\
                     }\n\
                     T& operator[](unsigned long i) { cb_bounds_check(i, len_val); return ptr[i]; }\n\
                     const T& operator[](unsigned long i) const { cb_bounds_check(i, len_val); return ptr[i]; }\n\
                     Span<T> as_span() { return Span<T>(ptr, len_val); }\n\
                     bool grow() {\n\
                         cb_rt_check_alloc(\"Vec::grow\");\n\
                         unsigned long new_cap = cap_val ? cap_val * 2UL : 8UL;\n\
                         T* next = static_cast<T*>(malloc(new_cap * sizeof(T)));\n\
                         if (!next) { return false; }\n\
                         for (unsigned long i = 0UL; i < len_val; ++i) {\n\
                             ::new (&next[i]) T(static_cast<T&&>(ptr[i]));\n\
                             ptr[i].~T();\n\
                         }\n\
                         if (ptr) { free(ptr); }\n\
                         ptr = next;\n\
                         cap_val = new_cap;\n\
                         return true;\n\
                     }\n\
                     void push(const T& v) {\n\
                         if (len_val == cap_val && !grow()) { cb_oom((cap_val ? cap_val * 2UL : 8UL) * sizeof(T)); }\n\
                         ::new (&ptr[len_val++]) T(v);\n\
                     }\n\
                     void push(T&& v) {\n\
                         if (len_val == cap_val && !grow()) { cb_oom((cap_val ? cap_val * 2UL : 8UL) * sizeof(T)); }\n\
                         ::new (&ptr[len_val++]) T(static_cast<T&&>(v));\n\
                     }\n\
                     Result<bool, AllocErr> try_push(const T& v) {\n\
                         if (len_val == cap_val && !grow()) { return Result<bool, AllocErr>(ErrTag(), AllocErr::OutOfMemory); }\n\
                         ::new (&ptr[len_val++]) T(v);\n\
                         return Result<bool, AllocErr>(true);\n\
                     }\n\
                     Result<bool, AllocErr> try_push(T&& v) {\n\
                         if (len_val == cap_val && !grow()) { return Result<bool, AllocErr>(ErrTag(), AllocErr::OutOfMemory); }\n\
                         ::new (&ptr[len_val++]) T(static_cast<T&&>(v));\n\
                         return Result<bool, AllocErr>(true);\n\
                     }\n\
                     Optional<T> pop() {\n\
                         if (len_val == 0UL) { return Optional<T>(); }\n\
                         len_val -= 1UL;\n\
                         Optional<T> out(static_cast<T&&>(ptr[len_val]));\n\
                         ptr[len_val].~T();\n\
                         return out;\n\
                     }\n\
                 };\n#endif\n",
            );
        }
        if self.uses_box {
            h.push_str(
                "\n#ifndef CB_RT_BOX\n#define CB_RT_BOX\n\
                 template<typename T>\n\
                 struct Box {\n\
                     T* ptr;\n\
                     explicit Box(const T& v) : ptr(nullptr) {\n\
                         cb_rt_check_alloc(\"Box::new\");\n\
                         ptr = static_cast<T*>(malloc(sizeof(T)));\n\
                         if (!ptr) { cb_oom(sizeof(T)); }\n\
                         ::new (ptr) T(v);\n\
                     }\n\
                     explicit Box(T&& v) : ptr(nullptr) {\n\
                         cb_rt_check_alloc(\"Box::new\");\n\
                         ptr = static_cast<T*>(malloc(sizeof(T)));\n\
                         if (!ptr) { cb_oom(sizeof(T)); }\n\
                         ::new (ptr) T(static_cast<T&&>(v));\n\
                     }\n\
                     Box(const Box&) = delete;\n\
                     Box& operator=(const Box&) = delete;\n\
                     Box(Box&& o) : ptr(o.ptr) { o.ptr = nullptr; }\n\
                     Box& operator=(Box&& o) {\n\
                         if (this != &o) {\n\
                             if (ptr) { ptr->~T(); free(ptr); }\n\
                             ptr = o.ptr;\n\
                             o.ptr = nullptr;\n\
                         }\n\
                         return *this;\n\
                     }\n\
                     ~Box() {\n\
                         if (ptr) { ptr->~T(); free(ptr); }\n\
                     }\n\
                     T& get() { return *ptr; }\n\
                     const T& get() const { return *ptr; }\n\
                 };\n#endif\n",
            );
        }
        if self.uses_hashmap {
            h.push_str(
                "\n#ifndef CB_RT_HASHMAP\n#define CB_RT_HASHMAP\n\
                 inline uint64_t cb_hash_mix(uint64_t x) {\n\
                     x ^= x >> 30;\n\
                     x *= 0xBF58476D1CE4E5B9ULL;\n\
                     x ^= x >> 27;\n\
                     x *= 0x94D049BB133111EBULL;\n\
                     x ^= x >> 31;\n\
                     return x;\n\
                 }\n\
                 inline uint64_t cb_hash_bytes(const char* s) {\n\
                     uint64_t h = 0xCBF29CE484222325ULL;\n\
                     if (!s) { return h; }\n\
                     while (*s) { h ^= static_cast<unsigned char>(*s++); h *= 0x100000001B3ULL; }\n\
                     return h;\n\
                 }\n\
                 template<typename K>\n\
                 inline uint64_t cb_hash_key(const K& k) { return cb_hash_mix(static_cast<uint64_t>(k)); }\n\
                 inline uint64_t cb_hash_key(const char* const& k) { return cb_hash_bytes(k); }\n\
                 inline uint64_t cb_hash_key(const String& k) { return cb_hash_bytes(k.as_str()); }\n\
                 template<typename K>\n\
                 inline bool cb_eq_key(const K& a, const K& b) { return a == b; }\n\
                 inline bool cb_eq_key(const char* const& a, const char* const& b) { return cb_str_eq(a, b); }\n\
                 inline bool cb_eq_key(const String& a, const String& b) { return cb_str_eq(a.as_str(), b.as_str()); }\n\
                 template<typename K, typename V>\n\
                 struct HashMap {\n\
                     K* keys;\n\
                     V* vals;\n\
                     unsigned char* states;\n\
                     unsigned long len_val;\n\
                     unsigned long used_val;\n\
                     unsigned long cap_val;\n\
                     HashMap() : keys(nullptr), vals(nullptr), states(nullptr), len_val(0UL), used_val(0UL), cap_val(0UL) {}\n\
                     HashMap(const HashMap&) = delete;\n\
                     HashMap& operator=(const HashMap&) = delete;\n\
                     HashMap(HashMap&& o) : keys(o.keys), vals(o.vals), states(o.states), len_val(o.len_val), used_val(o.used_val), cap_val(o.cap_val) {\n\
                         o.keys = nullptr; o.vals = nullptr; o.states = nullptr;\n\
                         o.len_val = 0UL; o.used_val = 0UL; o.cap_val = 0UL;\n\
                     }\n\
                     HashMap& operator=(HashMap&& o) {\n\
                         if (this != &o) {\n\
                             destroy_all();\n\
                             keys = o.keys; vals = o.vals; states = o.states;\n\
                             len_val = o.len_val; used_val = o.used_val; cap_val = o.cap_val;\n\
                             o.keys = nullptr; o.vals = nullptr; o.states = nullptr;\n\
                             o.len_val = 0UL; o.used_val = 0UL; o.cap_val = 0UL;\n\
                         }\n\
                         return *this;\n\
                     }\n\
                     void destroy_all() {\n\
                         for (unsigned long i = 0UL; i < cap_val; ++i) {\n\
                             if (states[i] == 1) { keys[i].~K(); vals[i].~V(); }\n\
                         }\n\
                         if (keys) { free(keys); }\n\
                         if (vals) { free(vals); }\n\
                         if (states) { free(states); }\n\
                         keys = nullptr; vals = nullptr; states = nullptr;\n\
                         len_val = 0UL; used_val = 0UL; cap_val = 0UL;\n\
                     }\n\
                     ~HashMap() { destroy_all(); }\n\
                     unsigned long len() const { return len_val; }\n\
                     unsigned long cap() const { return cap_val; }\n\
                     bool is_empty() const { return len_val == 0UL; }\n\
                     void clear() {\n\
                         for (unsigned long i = 0UL; i < cap_val; ++i) {\n\
                             if (states[i] == 1) { keys[i].~K(); vals[i].~V(); }\n\
                             states[i] = 0;\n\
                         }\n\
                         len_val = 0UL; used_val = 0UL;\n\
                     }\n\
                     void grow(unsigned long new_cap) {\n\
                         cb_rt_check_alloc(\"HashMap::grow\");\n\
                         K* nk = static_cast<K*>(malloc(new_cap * sizeof(K)));\n\
                         V* nv = static_cast<V*>(malloc(new_cap * sizeof(V)));\n\
                         unsigned char* ns = static_cast<unsigned char*>(malloc(new_cap));\n\
                         if (!nk || !nv || !ns) { cb_oom(new_cap * (sizeof(K) + sizeof(V) + 1UL)); }\n\
                         for (unsigned long i = 0UL; i < new_cap; ++i) { ns[i] = 0; }\n\
                         for (unsigned long i = 0UL; i < cap_val; ++i) {\n\
                             if (states[i] == 1) {\n\
                                 unsigned long start = static_cast<unsigned long>(cb_hash_key(keys[i]) % new_cap);\n\
                                 for (unsigned long step = 0UL; step < new_cap; ++step) {\n\
                                     unsigned long idx = (start + step) % new_cap;\n\
                                     if (ns[idx] == 0) {\n\
                                         ::new (&nk[idx]) K(static_cast<K&&>(keys[i]));\n\
                                         ::new (&nv[idx]) V(static_cast<V&&>(vals[i]));\n\
                                         ns[idx] = 1;\n\
                                         break;\n\
                                     }\n\
                                 }\n\
                                 keys[i].~K(); vals[i].~V();\n\
                             }\n\
                         }\n\
                         if (keys) { free(keys); }\n\
                         if (vals) { free(vals); }\n\
                         if (states) { free(states); }\n\
                         keys = nk; vals = nv; states = ns;\n\
                         cap_val = new_cap; used_val = len_val;\n\
                     }\n\
                     void set(const K& k, const V& v) {\n\
                         if (cap_val == 0UL || (used_val + 1UL) * 10UL >= cap_val * 7UL) {\n\
                             grow(cap_val ? cap_val * 2UL : 16UL);\n\
                         }\n\
                         unsigned long start = static_cast<unsigned long>(cb_hash_key(k) % cap_val);\n\
                         long first_tomb = -1;\n\
                         for (unsigned long step = 0UL; step < cap_val; ++step) {\n\
                             unsigned long idx = (start + step) % cap_val;\n\
                             if (states[idx] == 0) {\n\
                                 unsigned long target = (first_tomb >= 0) ? static_cast<unsigned long>(first_tomb) : idx;\n\
                                 if (states[target] == 0) { used_val += 1UL; }\n\
                                 ::new (&keys[target]) K(k);\n\
                                 ::new (&vals[target]) V(v);\n\
                                 states[target] = 1;\n\
                                 len_val += 1UL;\n\
                                 return;\n\
                             }\n\
                             if (states[idx] == 1 && cb_eq_key(keys[idx], k)) {\n\
                                 vals[idx] = v;\n\
                                 return;\n\
                             }\n\
                             if (states[idx] == 2 && first_tomb < 0) { first_tomb = static_cast<long>(idx); }\n\
                         }\n\
                     }\n\
                     Optional<V> get(const K& k) const {\n\
                         if (cap_val == 0UL) { return Optional<V>(); }\n\
                         unsigned long start = static_cast<unsigned long>(cb_hash_key(k) % cap_val);\n\
                         for (unsigned long step = 0UL; step < cap_val; ++step) {\n\
                             unsigned long idx = (start + step) % cap_val;\n\
                             if (states[idx] == 0) { return Optional<V>(); }\n\
                             if (states[idx] == 1 && cb_eq_key(keys[idx], k)) { return Optional<V>(vals[idx]); }\n\
                         }\n\
                         return Optional<V>();\n\
                     }\n\
                     bool contains(const K& k) const {\n\
                         if (cap_val == 0UL) { return false; }\n\
                         unsigned long start = static_cast<unsigned long>(cb_hash_key(k) % cap_val);\n\
                         for (unsigned long step = 0UL; step < cap_val; ++step) {\n\
                             unsigned long idx = (start + step) % cap_val;\n\
                             if (states[idx] == 0) { return false; }\n\
                             if (states[idx] == 1 && cb_eq_key(keys[idx], k)) { return true; }\n\
                         }\n\
                         return false;\n\
                     }\n\
                     bool remove(const K& k) {\n\
                         if (cap_val == 0UL) { return false; }\n\
                         unsigned long start = static_cast<unsigned long>(cb_hash_key(k) % cap_val);\n\
                         for (unsigned long step = 0UL; step < cap_val; ++step) {\n\
                             unsigned long idx = (start + step) % cap_val;\n\
                             if (states[idx] == 0) { return false; }\n\
                             if (states[idx] == 1 && cb_eq_key(keys[idx], k)) {\n\
                                 keys[idx].~K(); vals[idx].~V();\n\
                                 states[idx] = 2;\n\
                                 len_val -= 1UL;\n\
                                 return true;\n\
                             }\n\
                         }\n\
                         return false;\n\
                     }\n\
                 };\n#endif\n",
            );
        }

        // Forward extern C opaque type declarations (global scope, outside module namespace)
        if !self.extern_types.is_empty() {
            h.push('\n');
            for name in &self.extern_types {
                h.push_str(&format!("struct {};\n", name));
            }
        }

        // If any function in this module is emitted in the header (inline / generic),
        // place @header includes in the header so inline bodies can call extern C APIs.
        let has_hdr_fn = prog.items.iter().any(|raw_item| {
            let item = match raw_item {
                Item::Cfg { item, .. } => item.as_ref(),
                other => other,
            };
            match item {
                Item::Fn(f) => f.is_inline || !f.type_params.is_empty(),
                Item::Impl(im) => im
                    .methods
                    .iter()
                    .any(|m| m.is_inline || !m.type_params.is_empty()),
                _ => false,
            }
        });
        if has_hdr_fn {
            for item in &prog.items {
                if let Item::Header { path, .. } = item {
                    h.push_str(&format!("#include <{}>\n", path));
                }
            }
        }

        if let Some(ns) = self.wrap_namespace.clone() {
            h.push_str(&format!("\nnamespace {} {{\n", Self::escape_ident(&ns)));
        }

        // Import aliases and selective `using` declarations
        for item in &prog.items {
            if let Item::Import {
                name, alias, items, ..
            } = item
            {
                let leaf = format!("cb_mod_{}", Self::escape_ident(Self::mod_leaf(name)));
                if let Some(a) = alias {
                    let alias_ns = format!("cb_mod_alias_{}", Self::escape_ident(a));
                    h.push_str(&format!("namespace {} = {};\n", alias_ns, leaf));
                    self.imported_mods.insert(a.clone(), alias_ns);
                } else if items.is_empty() {
                    h.push_str(&format!("using namespace {};\n", leaf));
                    self.imported_mods
                        .insert(Self::mod_leaf(name).to_string(), leaf.clone());
                }
                for sym in items {
                    if sym == "*" {
                        h.push_str(&format!("using namespace {};\n", leaf));
                    } else if let Some((orig, local)) = sym.split_once(':') {
                        let orig_esc = Self::escape_ident(orig);
                        let local_esc = Self::escape_ident(local);
                        self.fn_aliases
                            .insert(local.to_string(), format!("{}::{}", leaf, orig_esc));
                        h.push_str(&format!("// alias: {} -> {}::{}\n", local_esc, leaf, orig_esc));
                    } else {
                        h.push_str(&format!("using {}::{};\n", leaf, Self::escape_ident(sym)));
                    }
                }
            }
        }

        // Enums (plain enum class, or pure C++11 tagged union struct for payload enums)
        for item in &prog.items {
            if let Item::Enum(e) = item {
                let esc = Self::escape_ident(&e.name);
                let has_payload = e.variants.iter().any(|v| v.payload.is_some());
                if !has_payload {
                    h.push_str(&format!("\nenum class {} {{\n", esc));
                    for v in &e.variants {
                        if let Some(val) = v.value {
                            h.push_str(&format!("    {} = {},\n", Self::escape_ident(&v.name), val));
                        } else {
                            h.push_str(&format!("    {},\n", Self::escape_ident(&v.name)));
                        }
                    }
                    h.push_str("};\n");
                } else {
                    h.push_str(&format!("\nstruct {} {{\n", esc));
                    h.push_str("    enum class Tag {\n");
                    for v in &e.variants {
                        h.push_str(&format!("        {},\n", Self::escape_ident(&v.name)));
                    }
                    h.push_str("    };\n");
                    h.push_str("    Tag _tag;\n");
                    h.push_str("    union {\n");
                    for v in &e.variants {
                        if let Some(pty) = &v.payload {
                            h.push_str(&format!(
                                "        {} _v_{};\n",
                                self.emit_type(pty),
                                Self::escape_ident(&v.name)
                            ));
                        }
                    }
                    h.push_str("    };\n");
                    for v in &e.variants {
                        let vesc = Self::escape_ident(&v.name);
                        if let Some(pty) = &v.payload {
                            let pt = self.emit_type(pty);
                            h.push_str(&format!(
                                "    static {} {}({} v) {{ {} _e; _e._tag = Tag::{}; _e._v_{} = v; return _e; }}\n",
                                esc, vesc, pt, esc, vesc, vesc
                            ));
                        } else {
                            h.push_str(&format!(
                                "    static {} {}() {{ {} _e; _e._tag = Tag::{}; return _e; }}\n",
                                esc, vesc, esc, vesc
                            ));
                        }
                    }
                    h.push_str("};\n");
                }
            }
        }

        // Consts
        for item in &prog.items {
            if let Item::Const(c) = item {
                let cty = self.emit_type(&c.ty);
                let val = self.emit_expr(&c.value, Some(&c.ty));
                h.push_str(&format!(
                    "\nconstexpr {} {} = {};\n",
                    cty,
                    Self::escape_ident(&c.name),
                    val
                ));
            }
        }

        // Forward struct declarations (hoisting)
        if !struct_order.is_empty() {
            h.push('\n');
            for name in &struct_order {
                let sd = self.structs.get(name).unwrap();
                if !sd.decl.type_params.is_empty() {
                    h.push_str(&Self::template_header(&sd.decl.type_params));
                }
                h.push_str(&format!("struct {};\n", Self::escape_ident(name)));
            }
        }

        // Struct definitions in declaration order
        for name in &struct_order {
            let sd = self.structs.get(name).unwrap().clone();
            h.push('\n');
            h.push_str(&self.emit_struct_header(&sd));
        }

        // Function declarations / inline / template definitions in header
        let mut cpp = String::new();
        cpp.push_str(&format!("#include \"{}.h\"\n", self.stem));

        // Top-level @link, @header, and @raw blocks go at top of .cpp right after own header include
        for item in &prog.items {
            if let Item::Link { lib, .. } = item {
                cpp.push_str(&format!("\n// @link(\"{}\")\n", lib));
            }
            if !has_hdr_fn {
                if let Item::Header { path, .. } = item {
                    cpp.push_str(&format!("#include <{}>\n", path));
                }
            }
            if let Item::Raw(raw) = item {
                let inner = raw
                    .body
                    .strip_prefix('{')
                    .and_then(|s| s.strip_suffix('}'))
                    .unwrap_or(&raw.body)
                    .trim();
                cpp.push('\n');
                cpp.push_str(inner);
                cpp.push('\n');
            }
        }

        if let Some(ns) = self.wrap_namespace.clone() {
            cpp.push_str(&format!("\nnamespace {} {{\n", Self::escape_ident(&ns)));
        }

        for raw_item in &prog.items {
            let (cfg_guard, item) = match raw_item {
                Item::Cfg { cond, item, .. } => (Some(Self::cfg_macro(cond)), item.as_ref()),
                other => (None, other),
            };
            if let Item::Fn(f) = item {
                let is_hdr_def = f.is_inline || !f.type_params.is_empty();
                let sig = self.emit_fn_sig(f, None, true);
                if let Some(m) = &cfg_guard {
                    h.push_str(&format!("\n#if {}\n", m));
                }
                if is_hdr_def {
                    h.push('\n');
                    for wb in &f.where_bounds {
                        h.push_str(&format!("// where {}: {}\n", wb.param, wb.bound));
                    }
                    if !f.type_params.is_empty() {
                        h.push_str(&Self::template_header(&f.type_params));
                    }
                    if f.is_inline {
                        h.push_str("inline ");
                    }
                    h.push_str(&format!("{} {{\n", sig));
                    if f.is_realtime {
                        h.push_str("    CB_RTGuard _cb_rt_guard;\n");
                    }
                    self.push_fn_locals(f);
                    self.current_ret = f.ret_ty.clone();
                    h.push_str(&self.emit_stmts(&f.body.stmts, 1));
                    self.locals.clear();
                    self.current_ret = None;
                    h.push_str("}\n");
                } else {
                    h.push_str(&format!("{};\n", sig));
                }
                if cfg_guard.is_some() {
                    h.push_str("#endif\n");
                }
            }
        }

        if let Some(ns) = self.wrap_namespace.clone() {
            h.push_str(&format!("\n}} // namespace {}\n", Self::escape_ident(&ns)));
        }
        h.push_str(&format!("\n#endif // {}\n", guard));

        // .cpp definitions: struct constructors, destructors, impl methods, free functions
        for name in &struct_order {
            let sd = self.structs.get(name).unwrap().clone();
            if !sd.decl.type_params.is_empty() {
                continue; // template struct members emitted inline in .h
            }
            cpp.push_str(&self.emit_struct_cpp(&sd));
        }

        for raw_item in &prog.items {
            let (cfg_guard, item) = match raw_item {
                Item::Cfg { cond, item, .. } => (Some(Self::cfg_macro(cond)), item.as_ref()),
                other => (None, other),
            };
            if let Item::Fn(f) = item {
                if f.is_inline || !f.type_params.is_empty() {
                    continue;
                }
                cpp.push('\n');
                if let Some(m) = &cfg_guard {
                    cpp.push_str(&format!("#if {}\n", m));
                }
                if self.test_mode && f.name == "main" {
                    if cfg_guard.is_some() {
                        cpp.push_str("#endif\n");
                    }
                    continue;
                }
                let sig = self.emit_fn_sig(f, None, false);
                cpp.push_str(&format!("{} {{\n", sig));
                if f.is_realtime {
                    cpp.push_str("    CB_RTGuard _cb_rt_guard;\n");
                }
                self.push_fn_locals(f);
                self.current_ret = f.ret_ty.clone();
                cpp.push_str(&self.emit_stmts(&f.body.stmts, 1));
                self.locals.clear();
                self.current_ret = None;
                cpp.push_str("}\n");
                if cfg_guard.is_some() {
                    cpp.push_str("#endif\n");
                }
            }
        }

        if self.test_mode {
            let mut tests: Vec<(String, &Block)> = Vec::new();
            for item in &prog.items {
                if let Item::Test { name, body, .. } = item {
                    tests.push((name.clone(), body));
                }
            }
            cpp.push_str("\nstatic bool _cb_assert(bool cond, const char* file, int line) {\n");
            cpp.push_str("    if (!cond) { fprintf(stderr, \"  FAIL: %s:%d: assertion failed\\n\", file, line); return false; }\n");
            cpp.push_str("    return true;\n}\n");
            for (i, (_tname, tbody)) in tests.iter().enumerate() {
                cpp.push_str(&format!("\nstatic bool _cb_test_{}() {{\n", i));
                cpp.push_str("    bool _cb_ok = true;\n");
                self.locals.push(HashMap::new());
                self.current_ret = None;
                for st in &tbody.stmts {
                    if let Stmt::Expr(Expr {
                        kind: ExprKind::Call { callee, args, .. },
                        span,
                        ..
                    }) = st
                    {
                        if matches!(&callee.kind, ExprKind::Ident(n) if n == "assert")
                            && args.len() == 1
                        {
                            let c = self.emit_expr(&args[0], None);
                            cpp.push_str(&format!(
                                "    if (!_cb_assert(({}), \"{}\", {})) {{ _cb_ok = false; return false; }}\n",
                                c, self.stem, span.line
                            ));
                            continue;
                        }
                    }
                    cpp.push_str(&self.emit_stmt(st, 1));
                }
                self.locals.pop();
                cpp.push_str("    return _cb_ok;\n}\n");
            }
            cpp.push_str("\nint main() {\n    int _cb_passed = 0;\n    int _cb_failed = 0;\n");
            for (i, (tname, _)) in tests.iter().enumerate() {
                let esc_name = tname.replace('\\', "\\\\").replace('"', "\\\"");
                cpp.push_str(&format!(
                    "    if (_cb_test_{}()) {{ printf(\"[PASS] {}\\n\"); ++_cb_passed; }} else {{ printf(\"[FAIL] {}\\n\"); ++_cb_failed; }}\n",
                    i, esc_name, esc_name
                ));
            }
            cpp.push_str("    printf(\"%d passed, %d failed\\n\", _cb_passed, _cb_failed);\n");
            cpp.push_str("    return _cb_failed == 0 ? 0 : 1;\n}\n");
        }

        if let Some(ns) = self.wrap_namespace.clone() {
            cpp.push_str(&format!("\n}} // namespace {}\n", Self::escape_ident(&ns)));
        }

        Generated {
            header: h,
            source: cpp,
        }
    }


    fn push_fn_locals(&mut self, f: &FnDecl) {
        let mut scope = HashMap::new();
        for p in &f.params {
            if let Some(ty_ref) = &p.ty {
                scope.insert(
                    p.name.clone(),
                    LocalInfo {
                        cpp_ty: self.emit_type(ty_ref),
                        ty_ref: Some(ty_ref.clone()),
                    },
                );
            }
        }
        self.locals.push(scope);
    }

    fn lookup_local(&self, name: &str) -> Option<&LocalInfo> {
        for s in self.locals.iter().rev() {
            if let Some(info) = s.get(name) {
                return Some(info);
            }
        }
        None
    }

}

fn _keep_ty_import(_: Ty) {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::check::optional::OptionalChecker;
    use crate::check::ownership::OwnershipChecker;
    use crate::check::types::TypeChecker;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn compile_with_clang(path: &str) {
        let stem = std::path::Path::new(path)
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap();
        let src = std::fs::read_to_string(path).unwrap();
        let tokens = Lexer::new(path, &src).tokenize().unwrap();
        let prog = Parser::new(path, &src, tokens).parse_program().unwrap();
        TypeChecker::new(path).check_program(&prog).unwrap();
        OwnershipChecker::new(path).check_program(&prog).unwrap();
        OptionalChecker::new(path).check_program(&prog).unwrap();

        let gen = Codegen::new(stem).generate(&prog);
        let tmp = std::env::temp_dir().join(format!("cibal_test_{}", stem));
        std::fs::create_dir_all(&tmp).unwrap();
        let h_path = tmp.join(format!("{}.h", stem));
        let cpp_path = tmp.join(format!("{}.cpp", stem));
        let o_path = tmp.join(format!("{}.o", stem));
        std::fs::write(&h_path, &gen.header).unwrap();
        std::fs::write(&cpp_path, &gen.source).unwrap();

        let status = test_cxx_compile(std::path::Path::new(&cpp_path), std::path::Path::new(&o_path), true, false);
        assert!(
            status.status.success(),
            "clang++ failed for {}:\n{}\n--- .h ---\n{}\n--- .cpp ---\n{}",
            path,
            String::from_utf8_lossy(&status.stderr),
            gen.header,
            gen.source
        );
    }

    fn test_cxx() -> String {
        std::env::var("CXX").unwrap_or_else(|_| "clang++".to_string())
    }

    fn is_msvc_cxx(cxx: &str) -> bool {
        let low = std::path::Path::new(cxx)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or(cxx)
            .to_ascii_lowercase();
        low == "cl" || low == "cl.exe"
    }

    fn test_cxx_compile(cpp: &std::path::Path, out: &std::path::Path, compile_only: bool, strict_warn: bool) -> std::process::Output {
        let cxx = test_cxx();
        let mut cmd = std::process::Command::new(&cxx);
        if is_msvc_cxx(&cxx) {
            cmd.args(["/nologo", "/std:c++14", "/EHsc"]);
            if compile_only {
                cmd.arg("/c");
                cmd.arg(format!("/Fo:{}", out.display()));
            } else {
                if let Some(dir) = out.parent() {
                    cmd.arg(format!("/Fo:{}{}", dir.display(), std::path::MAIN_SEPARATOR));
                }
                cmd.arg(format!("/Fe:{}", out.display()));
            }
            cmd.arg(cpp);
        } else {
            cmd.arg("-std=c++11");
            if strict_warn {
                cmd.args(["-Wall", "-Wextra", "-Werror"]);
            }
            if compile_only {
                cmd.arg("-c");
            }
            cmd.arg(cpp).arg("-o").arg(out);
        }
        cmd.output().expect("C++ compiler failed to spawn")
    }

    #[test]
    fn stage7_all_pass_fixtures_compile_with_clang11() {
        let entries = std::fs::read_dir("../examples/pass").unwrap();
        let mut count = 0;
        for entry in entries {
            let path = entry.unwrap().path();
            if path.extension().and_then(|e| e.to_str()) == Some("cib") {
                compile_with_clang(path.to_str().unwrap());
                count += 1;
            }
        }
        assert_eq!(count, 29);
    }

    #[test]
    fn stage7_new_features_compile_with_clang11() {
        let src = r#"
const LIMIT: usize = 3;
enum MyErr { None = 0, Bad }
@raw { extern "C" int abs(int); }
struct Res {
    val: i32;
    destroy { }
}
impl Res {
    fn get(self) -> i32 { return self.val; }
}
inline fn helper(brw r: i32) -> i32 {
    return @raw(brw r) -> i32 { return r + 1; };
}
fn main() -> i32 {
    var a: [3]i32 = [1, 2, 3];
    let s: str = "ok";
    let e: MyErr = MyErr.None;
    let m: Res? = some mov (var_r);
    return a[0] + helper(1);
}
"#;
        // Replace `some mov (var_r)` with a valid `var var_r` flow
        let src = src.replace(
            "let m: Res? = some mov (var_r);",
            "var r = Res { val: 7 };\n    let m: Res? = some mov r;",
        );
        let path = "new_features.cib";
        let tokens = Lexer::new(path, &src).tokenize().unwrap();
        let prog = Parser::new(path, &src, tokens).parse_program().unwrap();
        TypeChecker::new(path).check_program(&prog).unwrap();
        OwnershipChecker::new(path).check_program(&prog).unwrap();
        OptionalChecker::new(path).check_program(&prog).unwrap();

        let gen = Codegen::new("new_features").generate(&prog);
        let tmp = std::env::temp_dir().join("cibal_test_new_features");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("new_features.h"), &gen.header).unwrap();
        std::fs::write(tmp.join("new_features.cpp"), &gen.source).unwrap();

        let out = test_cxx_compile(&tmp.join("new_features.cpp"), &tmp.join("new_features.o"), true, false);
        assert!(
            out.status.success(),
            "clang++ failed:\n{}\n--- .h ---\n{}\n--- .cpp ---\n{}",
            String::from_utf8_lossy(&out.stderr),
            gen.header,
            gen.source
        );
    }

    #[test]
    fn v04_1_orelse_defer_discard_and_warnings() {
        let src = r#"
@copy struct Big {
    a: [16]i32;
}
fn get_val() -> i32 { return 7; }
fn maybe(flag: bool) -> i32? {
    if flag { return some 42; }
    return nil;
}
fn try_get(flag: bool) -> Result<i32, i32> {
    if flag { return ok 10; }
    return err 99;
}
fn defer_lifo(mut log: i32) -> i32 {
    defer log = log * 10 + 1;
    defer { log = log * 10 + 2; }
    return log;
}
fn main() -> i32 {
    let _ = get_val();
    let _ = get_val();
    let a = maybe(true) orelse 0;
    let b = maybe(false) orelse 5;
    let c = try_get(true) orelse 0;
    let d = try_get(false) orelse 3;
    var acc = 0;
    let _ = defer_lifo(acc);
    let unused_ret_check = 0;
    get_val();
    let b1 = Big { a: [0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0] };
    let b2 = b1;
    let _ = b2;
    if (a + b + c + d) != 60 { return 1; }
    if acc != 21 { return 2; }
    return unused_ret_check;
}
"#;
        let path = "v04_1.cib";
        let tokens = Lexer::new(path, src).tokenize().unwrap();
        let prog = Parser::new(path, src, tokens).parse_program().unwrap();
        let mut tc = TypeChecker::new(path);
        tc.check_program(&prog).unwrap();
        let warnings = tc.take_warnings();
        assert!(
            warnings.iter().any(|w| w.code == "W2001"),
            "expected W2001 warning, got {:?}",
            warnings
        );
        assert!(
            warnings.iter().any(|w| w.code == "W2002"),
            "expected W2002 warning, got {:?}",
            warnings
        );
        OwnershipChecker::new(path).check_program(&prog).unwrap();
        OptionalChecker::new(path).check_program(&prog).unwrap();

        let gen = Codegen::new("v04_1").generate(&prog);
        assert!(gen.header.contains("CB_Defer"), "expected CB_Defer in header");
        let tmp = std::env::temp_dir().join("cibal_test_v04_1");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("v04_1.h"), &gen.header).unwrap();
        std::fs::write(tmp.join("v04_1.cpp"), &gen.source).unwrap();

        let bin = tmp.join("v04_1");
        let out = test_cxx_compile(&tmp.join("v04_1.cpp"), &&bin, false, false);
        assert!(
            out.status.success(),
            "clang++ failed:\n{}\n--- .h ---\n{}\n--- .cpp ---\n{}",
            String::from_utf8_lossy(&out.stderr),
            gen.header,
            gen.source
        );
        let run = std::process::Command::new(&bin).status().unwrap();
        assert_eq!(run.code(), Some(0), "expected exit 0, got {:?}", run.code());
    }

    #[test]
    fn v04_1_orelse_non_optional_is_e2004() {
        let src = "fn main() -> i32 { let x = 5 orelse 0; return x; }";
        let tokens = Lexer::new("t.cib", src).tokenize().unwrap();
        let prog = Parser::new("t.cib", src, tokens).parse_program().unwrap();
        let err = TypeChecker::new("t.cib").check_program(&prog).unwrap_err();
        assert_eq!(err.code, "E2004");
    }

    #[test]
    fn v04_2_in_range_pow_and_dot_enum_run_with_clang11() {
        let src = r#"
enum Color { Red, Green, Blue }
fn pick_green() -> Color { return .Green; }
fn main() -> i32 {
    let x = 5;
    if !(x in 0..10) { return 1; }
    if x in 0..5 { return 2; }
    if (2 + 3) in 0..5 { return 3; }

    let p = 2 ** 3 ** 2;
    if p != 512 { return 4; }
    let fp: f64 = 2.0 ** 3.0;
    if fp != 8.0 { return 5; }

    var c: Color = .Red;
    if c != .Red { return 6; }
    c = pick_green();
    if c != .Green { return 7; }
    if .Blue == c { return 8; }
    return 0;
}
"#;
        let path = "v04_2.cib";
        let tokens = Lexer::new(path, src).tokenize().unwrap();
        let prog = Parser::new(path, src, tokens).parse_program().unwrap();
        TypeChecker::new(path).check_program(&prog).unwrap();
        OwnershipChecker::new(path).check_program(&prog).unwrap();
        OptionalChecker::new(path).check_program(&prog).unwrap();

        let gen = Codegen::new("v04_2").generate(&prog);
        assert!(gen.header.contains("cb_pow_i"), "expected cb_pow_i in header");
        assert!(gen.header.contains("#include <cmath>"), "expected <cmath> in header");
        let tmp = std::env::temp_dir().join("cibal_test_v04_2");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("v04_2.h"), &gen.header).unwrap();
        std::fs::write(tmp.join("v04_2.cpp"), &gen.source).unwrap();

        let bin = tmp.join("v04_2");
        let out = test_cxx_compile(&tmp.join("v04_2.cpp"), &&bin, false, false);
        assert!(
            out.status.success(),
            "clang++ failed:\n{}\n--- .h ---\n{}\n--- .cpp ---\n{}",
            String::from_utf8_lossy(&out.stderr),
            gen.header,
            gen.source
        );
        let run = std::process::Command::new(&bin).status().unwrap();
        assert_eq!(run.code(), Some(0), "expected exit 0, got {:?}", run.code());
    }

    #[test]
    fn v04_2_invalid_dot_enum_is_e2001() {
        let src = "enum Color { Red } fn main() -> i32 { let c: Color = .Blue; return 0; }";
        let tokens = Lexer::new("t.cib", src).tokenize().unwrap();
        let prog = Parser::new("t.cib", src, tokens).parse_program().unwrap();
        let err = TypeChecker::new("t.cib").check_program(&prog).unwrap_err();
        assert_eq!(err.code, "E2001");
    }

    #[test]
    fn v04_3_match_raw_out_link_cfg_run_with_clang11() {
        let src = r#"
@link("m");
enum Status { Ok, Err }
@cfg(linux)
fn os_tag() -> i32 { return 7; }
fn check_res(r: Result<i32, i32>) -> i32 {
    var out_v = 0;
    match r {
        ok v => out_v = v,
        err e => out_v = -e,
    }
    return out_v;
}
fn check_opt(o: i32?) -> i32 {
    var out_v = 0;
    match o {
        some v => { out_v = v + 1; },
        nil => out_v = -1,
    }
    return out_v;
}
fn check_enum(s: Status) -> i32 {
    var out_v = 0;
    match s {
        .Ok => out_v = 10,
        Status.Err => out_v = 20,
    }
    return out_v;
}
fn main() -> i32 {
    if check_res(ok 5) != 5 { return 1; }
    if check_res(err 3) != -3 { return 2; }
    if check_opt(some 9) != 10 { return 3; }
    if check_opt(nil) != -1 { return 4; }
    if check_enum(.Ok) != 10 { return 5; }
    if check_enum(.Err) != 20 { return 6; }

    var x = 1;
    let moved_x = mov x;
    @raw(out x) { x = 42; }
    if x + moved_x != 43 { return 7; }
    var tag_v = 7;
    @raw(mut tag_v) {
#if defined(__linux__)
        tag_v = os_tag();
#endif
    }
    if tag_v != 7 { return 8; }
    return 0;
}
"#;
        let path = "v04_3.cib";
        let tokens = Lexer::new(path, src).tokenize().unwrap();
        let prog = Parser::new(path, src, tokens).parse_program().unwrap();
        TypeChecker::new(path).check_program(&prog).unwrap();
        OwnershipChecker::new(path).check_program(&prog).unwrap();
        OptionalChecker::new(path).check_program(&prog).unwrap();

        let gen = Codegen::new("v04_3").generate(&prog);
        assert!(gen.source.contains("// @link(\"m\")"));
        assert!(gen.header.contains("#if defined(__linux__)"));
        assert!(gen.source.contains("#if defined(__linux__)"));
        let tmp = std::env::temp_dir().join("cibal_test_v04_3");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("v04_3.h"), &gen.header).unwrap();
        std::fs::write(tmp.join("v04_3.cpp"), &gen.source).unwrap();

        let bin = tmp.join("v04_3");
        let out = test_cxx_compile(&tmp.join("v04_3.cpp"), &&bin, false, false);
        assert!(
            out.status.success(),
            "clang++ failed:\n{}\n--- .h ---\n{}\n--- .cpp ---\n{}",
            String::from_utf8_lossy(&out.stderr),
            gen.header,
            gen.source
        );
        let run = std::process::Command::new(&bin).status().unwrap();
        assert_eq!(run.code(), Some(0), "expected exit 0, got {:?}", run.code());
    }

    #[test]
    fn v05_match_expr_where_w2003_orelse_diverge_run_with_clang11() {
        let src = r#"
struct Holder[T] where T: Copy {
    v: T;
}
fn identity[T](x: T) -> T where T: Copy {
    return x;
}
fn maybe(flag: bool) -> i32? {
    if flag { return some 21; }
    return nil;
}
fn try_val(flag: bool) -> Result<i32, i32> {
    if flag { return ok 10; }
    return err 77;
}
fn unwrap_or_err(flag: bool) -> i32 {
    let a = maybe(flag) orelse return -1;
    let b = try_val(flag) orelse return -2;
    return a + b;
    let _ = 999;
}
fn loop_orelse() -> i32 {
    var sum = 0;
    for i in 0..4 {
        var o: i32? = some i;
        if i == 2 { o = nil; }
        let v = o orelse continue;
        sum = sum + v;
    }
    return sum;
}
fn main() -> i32 {
    let r = try_val(true);
    let m = match r {
        ok v => v * 2,
        err e => -e,
    };
    if m != 20 { return 1; }
    let n = match maybe(false) {
        some v => v,
        nil => 5,
    };
    if n != 5 { return 2; }
    if unwrap_or_err(true) != 31 { return 3; }
    if unwrap_or_err(false) != -1 { return 4; }
    if identity(7) != 7 { return 5; }
    if loop_orelse() != 4 { return 6; }
    return 0;
}
"#;
        let path = "v05.cib";
        let tokens = Lexer::new(path, src).tokenize().unwrap();
        let prog = Parser::new(path, src, tokens).parse_program().unwrap();
        let mut tc = TypeChecker::new(path);
        tc.check_program(&prog).unwrap();
        let warnings = tc.take_warnings();
        assert!(
            warnings.iter().any(|w| w.code == "W2003"),
            "expected W2003 unreachable warning, got {:?}",
            warnings
        );
        OwnershipChecker::new(path).check_program(&prog).unwrap();
        OptionalChecker::new(path).check_program(&prog).unwrap();

        let gen = Codegen::new("v05").generate(&prog);
        assert!(gen.header.contains("// where T: Copy"));
        let tmp = std::env::temp_dir().join("cibal_test_v05");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("v05.h"), &gen.header).unwrap();
        std::fs::write(tmp.join("v05.cpp"), &gen.source).unwrap();

        let bin = tmp.join("v05");
        let out = test_cxx_compile(&tmp.join("v05.cpp"), &&bin, false, false);
        assert!(
            out.status.success(),
            "clang++ failed:\n{}\n--- .h ---\n{}\n--- .cpp ---\n{}",
            String::from_utf8_lossy(&out.stderr),
            gen.header,
            gen.source
        );
        let run = std::process::Command::new(&bin).status().unwrap();
        assert_eq!(run.code(), Some(0), "expected exit 0, got {:?}", run.code());
    }

    #[test]
    fn v05_invalid_where_param_is_e2012() {
        let src = "fn f[T](x: T) -> T where U: Copy { return x; } fn main() -> i32 { return 0; }";
        let tokens = Lexer::new("t.cib", src).tokenize().unwrap();
        let prog = Parser::new("t.cib", src, tokens).parse_program().unwrap();
        let err = TypeChecker::new("t.cib").check_program(&prog).unwrap_err();
        assert_eq!(err.code, "E2012");
    }

    #[test]
    fn v06_copy_struct_with_string_is_e2007() {
        let src = "@copy struct Bad { s: String; } fn main() -> i32 { return 0; }";
        let tokens = Lexer::new("t.cib", src).tokenize().unwrap();
        let prog = Parser::new("t.cib", src, tokens).parse_program().unwrap();
        let err = OptionalChecker::new("t.cib").check_program(&prog).unwrap_err();
        assert_eq!(err.code, "E2007");
    }

    #[test]
    fn v08_default_brw_param_for_string_runs_with_clang11() {
        let src = r#"
fn measure(s: String) -> usize {
    return s.len();
}
fn main() -> i32 {
    let s = String.from("hello");
    let n1 = measure(s);
    let n2 = measure(s);
    if n1 != 5 || n2 != 5 { return 1; }
    return 0;
}
"#;
        let path = "v08.cib";
        let tokens = Lexer::new(path, src).tokenize().unwrap();
        let prog = Parser::new(path, src, tokens).parse_program().unwrap();
        TypeChecker::new(path).check_program(&prog).unwrap();
        OwnershipChecker::new(path).check_program(&prog).unwrap();
        OptionalChecker::new(path).check_program(&prog).unwrap();
        let gen = Codegen::new("v08").generate(&prog);
        assert!(
            gen.header.contains("measure(const String& s)"),
            "expected default brw param in header:\n{}",
            gen.header
        );
        let tmp = std::env::temp_dir().join("cibal_test_v08");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("v08.h"), &gen.header).unwrap();
        std::fs::write(tmp.join("v08.cpp"), &gen.source).unwrap();
        let bin = tmp.join("v08");
        let out = test_cxx_compile(&tmp.join("v08.cpp"), &&bin, false, false);
        assert!(
            out.status.success(),
            "clang++ failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
        let run = std::process::Command::new(&bin).status().unwrap();
        assert_eq!(run.code(), Some(0));
    }

    #[test]
    fn v08_move_only_assign_without_mov_is_e3007() {
        let src = r#"
fn main() -> i32 {
    var s = String.from("hi");
    let t = s;
    return 0;
}
"#;
        let tokens = Lexer::new("t.cib", src).tokenize().unwrap();
        let prog = Parser::new("t.cib", src, tokens).parse_program().unwrap();
        let err = TypeChecker::new("t.cib").check_program(&prog).unwrap_err();
        assert_eq!(err.code, "E3007");
    }

    #[test]
    fn v08_underscore_literal_suffixes() {
        let src = r#"
fn main() -> i32 {
    let a = 1_000_i64;
    let b = 0xFF_u8;
    let c = 0b1010_u8;
    let d = 0.5_f32;
    let e = 3.14_f64;
    if a != 1000_i64 { return 1; }
    if b != 255_u8 { return 2; }
    if c != 10_u8 { return 3; }
    if d != 0.5_f32 { return 4; }
    if e != 3.14_f64 { return 5; }
    return 0;
}
"#;
        let tokens = Lexer::new("sfx.cib", src).tokenize().unwrap();
        let prog = Parser::new("sfx.cib", src, tokens).parse_program().unwrap();
        TypeChecker::new("sfx.cib").check_program(&prog).unwrap();
        OwnershipChecker::new("sfx.cib").check_program(&prog).unwrap();
        OptionalChecker::new("sfx.cib").check_program(&prog).unwrap();
        let gen = Codegen::new("sfx").generate(&prog);
        let tmp = std::env::temp_dir().join("cibal_test_sfx");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("sfx.h"), &gen.header).unwrap();
        std::fs::write(tmp.join("sfx.cpp"), &gen.source).unwrap();
        let bin = tmp.join("sfx");
        let out = test_cxx_compile(&tmp.join("sfx.cpp"), &bin, false, false);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(std::process::Command::new(&bin).status().unwrap().code(), Some(0));

        // Float with int suffix rejected (E1001)
        let e1 = Lexer::new("t.cib", "let x = 0.5_i32;").tokenize().unwrap_err();
        assert_eq!(e1.code, "E1001");

        // Overflow rejected (E2010)
        let t2 = Lexer::new("t.cib", "fn main() -> i32 { let x = 300_i8; return 0; }").tokenize().unwrap();
        let p2 = Parser::new("t.cib", "fn main() -> i32 { let x = 300_i8; return 0; }", t2).parse_program().unwrap();
        assert_eq!(TypeChecker::new("t.cib").check_program(&p2).unwrap_err().code, "E2010");
    }

    #[test]
    fn v09_compound_assign_and_for_inclusive_discard() {
        let src = r#"
fn main() -> i32 {
    var x = 1;
    x += 4;
    x *= 3;
    x -= 5;
    x /= 2;
    x <<= 1;
    x |= 1;
    if x != 11 { return 1; }

    var sum = 0;
    for i in 1..=4 {
        sum += i;
    }
    if sum != 10 { return 2; }

    var count = 0;
    for _ in 0..3 {
        for _ in 0..2 {
            count += 1;
        }
    }
    if count != 6 { return 3; }
    return 0;
}
"#;
        let tokens = Lexer::new("v09.cib", src).tokenize().unwrap();
        let prog = Parser::new("v09.cib", src, tokens).parse_program().unwrap();
        TypeChecker::new("v09.cib").check_program(&prog).unwrap();
        OwnershipChecker::new("v09.cib").check_program(&prog).unwrap();
        OptionalChecker::new("v09.cib").check_program(&prog).unwrap();
        let gen = Codegen::new("v09").generate(&prog);
        let tmp = std::env::temp_dir().join("cibal_test_v09");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("v09.h"), &gen.header).unwrap();
        std::fs::write(tmp.join("v09.cpp"), &gen.source).unwrap();
        let bin = tmp.join("v09");
        let out = test_cxx_compile(&tmp.join("v09.cpp"), &bin, false, false);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(std::process::Command::new(&bin).status().unwrap().code(), Some(0));
    }

    #[test]
    fn v10_vec_copy_error_and_caret_format() {
        let src = "@copy struct Bad { v: Vec<i32>; } fn main() -> i32 { return 0; }";
        let tokens = Lexer::new("t.cib", src).tokenize().unwrap();
        let prog = Parser::new("t.cib", src, tokens).parse_program().unwrap();
        let err = OptionalChecker::new("t.cib").check_program(&prog).unwrap_err();
        assert_eq!(err.code, "E2007");

        let d = crate::diag::Diagnostic::new("a.cib", 2, 5, "E2001", "mismatch");
        let pretty = d.format_with_source("fn main() -> i32 {\n    let x: i32 = 1.5;\n    return 0;\n}");
        assert!(pretty.contains("2 |     let x: i32 = 1.5;"));
        assert!(pretty.contains("^"));
    }

    #[test]
    fn v11_block_scope_borrow_defer_sibling_and_w2003() {
        let src = r#"
fn main() -> i32 {
    var x = 1;
    {
        brw r = x;
        if r != 1 { return 1; }
    }
    x = 2;

    var trace = 0;
    {
        defer trace = trace * 10 + 1;
        trace = 2;
    }
    trace = trace * 10 + 3;
    if trace != 213 { return 2; }

    { let i = 10; if i != 10 { return 3; } }
    { let i = 20; if i != 20 { return 4; } }

    if x == 2 {
        { return 0; }
        let _ = 999;
    }
    return 5;
}
"#;
        let tokens = Lexer::new("v11.cib", src).tokenize().unwrap();
        let prog = Parser::new("v11.cib", src, tokens).parse_program().unwrap();
        let mut tc = TypeChecker::new("v11.cib");
        tc.check_program(&prog).unwrap();
        let warnings = tc.take_warnings();
        assert!(
            warnings.iter().any(|w| w.code == "W2003"),
            "expected W2003 after terminating block, got {:?}",
            warnings
        );
        OwnershipChecker::new("v11.cib").check_program(&prog).unwrap();
        OptionalChecker::new("v11.cib").check_program(&prog).unwrap();
        let gen = Codegen::new("v11").generate(&prog);
        let tmp = std::env::temp_dir().join("cibal_test_v11");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("v11.h"), &gen.header).unwrap();
        std::fs::write(tmp.join("v11.cpp"), &gen.source).unwrap();
        let bin = tmp.join("v11");
        let out = test_cxx_compile(&tmp.join("v11.cpp"), &bin, false, false);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(std::process::Command::new(&bin).status().unwrap().code(), Some(0));
    }

    #[test]
    fn v11_block_scope_edge_cases() {
        // 1. Nested shadowing forbidden (E3001)
        let s1 = "fn main() -> i32 { var x = 1; { brw x = x; let _ = x; } return 0; }";
        let t1 = Lexer::new("t1.cib", s1).tokenize().unwrap();
        let p1 = Parser::new("t1.cib", s1, t1).parse_program().unwrap();
        assert_eq!(TypeChecker::new("t1.cib").check_program(&p1).unwrap_err().code, "E3001");

        // 2. Outer borrow still active after inner block closes (E3005)
        let s2 = "fn main() -> i32 { var x = 1; { brw a = x; { brw b = x; let _ = b; } mut c = x; let _ = a; let _ = c; } return 0; }";
        let t2 = Lexer::new("t2.cib", s2).tokenize().unwrap();
        let p2 = Parser::new("t2.cib", s2, t2).parse_program().unwrap();
        TypeChecker::new("t2.cib").check_program(&p2).unwrap();
        assert_eq!(OwnershipChecker::new("t2.cib").check_program(&p2).unwrap_err().code, "E3005");

        // 3. Move inside block persists outside (E3006)
        let s3 = "fn main() -> i32 { var x = 1; { let _ = mov x; } let _ = x; return 0; }";
        let t3 = Lexer::new("t3.cib", s3).tokenize().unwrap();
        let p3 = Parser::new("t3.cib", s3, t3).parse_program().unwrap();
        TypeChecker::new("t3.cib").check_program(&p3).unwrap();
        assert_eq!(OwnershipChecker::new("t3.cib").check_program(&p3).unwrap_err().code, "E3006");
    }

    #[test]
    fn v12_trait_missing_method_and_bound_errors() {
        // Missing required method in impl Trait for Type -> E2001
        let s1 = "trait Draw { fn draw(self); } struct Box { x: i32 = 0; } impl Draw for Box { } fn main() -> i32 { return 0; }";
        let t1 = Lexer::new("t1.cib", s1).tokenize().unwrap();
        let p1 = Parser::new("t1.cib", s1, t1).parse_program().unwrap();
        assert_eq!(TypeChecker::new("t1.cib").check_program(&p1).unwrap_err().code, "E2001");

        // Calling generic fn with type not implementing trait -> E2001
        let s2 = "trait Draw { fn draw(self); } struct Rock { x: i32 = 0; } fn render[T](a: T) where T: Draw { a.draw(); } fn main() -> i32 { let r = Rock { x: 1 }; render(r); return 0; }";
        let t2 = Lexer::new("t2.cib", s2).tokenize().unwrap();
        let p2 = Parser::new("t2.cib", s2, t2).parse_program().unwrap();
        assert_eq!(TypeChecker::new("t2.cib").check_program(&p2).unwrap_err().code, "E2001");
    }

    #[test]
    fn v23_combinatorial_edge_cases_and_let_moveonly_return_e3007() {
        // Returning immutable 'let' binding of move-only type must be rejected early (E3007)
        let bad = r#"
fn f(flag: bool) -> String {
    let out = match flag {
        true => f"yes_{1}",
        false => String.from("no"),
    };
    return out;
}
fn main() -> i32 { let _ = f(true); return 0; }
"#;
        let bt = Lexer::new("bad.cib", bad).tokenize().unwrap();
        let bp = Parser::new("bad.cib", bad, bt).parse_program().unwrap();
        assert_eq!(
            TypeChecker::new("bad.cib").check_program(&bp).unwrap_err().code,
            "E3007"
        );

        // Combinatorial edge cases: nested move-only structs + Vec<String> + self comparison
        // + Optional/Result + reassignment + inheritance reverse destroy order + match + defer
        let src = r#"
struct Tag {
    label: String;
}
struct Container {
    tag: Tag;
    items: Vec<String>;
}
impl Container {
    fn has_item(self, target: str) -> bool {
        let n = self.items.len() as i32;
        for i in 0..n {
            if self.items[i].as_str() == target { return true; }
        }
        return false;
    }
    fn label_matches(self, target: str) -> bool {
        return self.tag.label.as_str() == target;
    }
}
fn make_container(name: str, count: i32) -> Container? {
    if count < 0 { return nil; }
    var items: Vec<String> = Vec.new();
    for i in 0..count { items.push(f"{name}_{i}"); }
    var tag = Tag { label: String.from(name) };
    return some Container { tag: mov tag, items: mov items };
}
fn try_make_container(name: str, count: i32) -> Result<Container, i32> {
    if count <= 0 { return err -1; }
    var items: Vec<String> = Vec.new();
    for i in 0..count { items.push(f"{name}_{i}"); }
    var tag = Tag { label: String.from(name) };
    return ok Container { tag: mov tag, items: mov items };
}
struct ParentDtor {
    log_ptr: rawptr;
    p_name: String;
    destroy {
        let lp = self.log_ptr;
        @raw(val lp) {
            int* p = static_cast<int*>(lp);
            if (p != nullptr) { *p = (*p) * 10 + 1; }
        }
    }
}
struct ChildDtor: ParentDtor {
    c_name: String;
    destroy {
        let lp = self.log_ptr;
        @raw(val lp) {
            int* p = static_cast<int*>(lp);
            if (p != nullptr) { *p = (*p) * 10 + 2; }
        }
    }
}
fn check_dtor_order() -> i32 {
    var log = 0;
    {
        var ptr: rawptr = nil;
        @raw(mut log, mut ptr) { ptr = &log; }
        let _c = ChildDtor {
            log_ptr: ptr,
            p_name: String.from("parent"),
            c_name: String.from("child"),
        };
    }
    return log;
}
fn match_move_only(flag: bool) -> String {
    var out = match flag {
        true => f"yes_{1}",
        false => String.from("no"),
    };
    return out;
}
fn defer_early_return(mut log: i32) -> i32 {
    defer log = log * 10 + 1;
    defer log = log * 10 + 2;
    if log == 0 { return 7; }
    return 0;
}
fn main() -> i32 {
    if let c = make_container("item", 3) {
        if !c.label_matches("item") { return 1; }
        if !c.has_item("item_2") { return 2; }
        if c.has_item("item_9") { return 3; }
    }
    if let ok c2 = try_make_container("ok", 2) {
        if !c2.has_item("ok_1") { return 4; }
    }
    var dst = Container { tag: Tag { label: String.from("a") }, items: Vec.new() };
    var src = Container { tag: Tag { label: String.from("b") }, items: Vec.new() };
    src.items.push(String.from("hello"));
    dst = mov src;
    if !dst.label_matches("b") || !dst.has_item("hello") { return 5; }
    if check_dtor_order() != 21 { return 6; }
    let m1 = match_move_only(true);
    let m2 = match_move_only(false);
    if m1.as_str() != "yes_1" || m2.as_str() != "no" { return 7; }
    var dlog = 0;
    if defer_early_return(dlog) != 7 || dlog != 21 { return 8; }
    return 0;
}
"#;
        let t = Lexer::new("edge.cib", src).tokenize().unwrap();
        let p = Parser::new("edge.cib", src, t).parse_program().unwrap();
        TypeChecker::new("edge.cib").check_program(&p).unwrap();
        OwnershipChecker::new("edge.cib").check_program(&p).unwrap();
        OptionalChecker::new("edge.cib").check_program(&p).unwrap();
        let gen = Codegen::new("edge").generate(&p);
        let dir = std::env::temp_dir().join("cibal_v23_edge_test");
        let _ = std::fs::create_dir_all(&dir);
        let h_path = dir.join("edge.h");
        let cpp_path = dir.join("edge.cpp");
        let bin_path = dir.join("edge_bin");
        std::fs::write(&h_path, gen.header).unwrap();
        std::fs::write(&cpp_path, gen.source).unwrap();
        let status = test_cxx_compile(std::path::Path::new(cpp_path.to_str().unwrap()), std::path::Path::new(bin_path.to_str().unwrap()), false, true).status;
        assert!(status.success(), "clang++ -Wall -Wextra -Werror failed");
        let run = std::process::Command::new(&bin_path)
            .status()
            .expect("edge_bin failed to run");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(run.success(), "edge_bin exited with {:?}", run.code());
    }

    #[test]
    fn v23_impl_calls_same_name_free_fn() {
        let src = r#"
@copy struct Counter { val: i32 = 0; }
fn next(mut c: Counter) -> i32 {
    c.val += 1;
    return c.val;
}
fn reset(mut c: Counter) {
    c.val = 0;
}
impl Counter {
    fn next(mut self) -> i32 { return next(self); }
    fn reset(mut self) { reset(self); }
}
fn main() -> i32 {
    var c = Counter { val: 10 };
    if c.next() != 11 { return 1; }
    if c.next() != 12 { return 2; }
    c.reset();
    if c.val != 0 { return 3; }
    return 0;
}
"#;
        let t = Lexer::new("shadow.cib", src).tokenize().unwrap();
        let p = Parser::new("shadow.cib", src, t).parse_program().unwrap();
        TypeChecker::new("shadow.cib").check_program(&p).unwrap();
        OwnershipChecker::new("shadow.cib").check_program(&p).unwrap();
        let gen = Codegen::new("shadow").generate(&p);
        let dir = std::env::temp_dir().join("cibal_v23_shadow_test");
        let _ = std::fs::create_dir_all(&dir);
        let h_path = dir.join("shadow.h");
        let cpp_path = dir.join("shadow.cpp");
        let bin_path = dir.join("shadow_bin");
        std::fs::write(&h_path, gen.header).unwrap();
        std::fs::write(&cpp_path, gen.source).unwrap();
        let status = test_cxx_compile(std::path::Path::new(cpp_path.to_str().unwrap()), std::path::Path::new(bin_path.to_str().unwrap()), false, true).status;
        assert!(status.success(), "clang++ -Wall -Wextra -Werror failed");
        let run = std::process::Command::new(&bin_path)
            .status()
            .expect("shadow_bin failed to run");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(run.success(), "shadow_bin exited with {:?}", run.code());
    }

    #[test]
    fn v25_u64_or_guard_box_hashmap() {
        let src = r#"
enum Color { Red, Green, Blue }

fn classify(n: i32) -> i32 {
    let r = match n {
        1 | 2 | 3 => 10,
        _ if n > 100 => 20,
        _ => 30,
    };
    return r;
}

fn check_opt_guard(o: i32?) -> i32 {
    match o {
        some v if v > 10 => { return v; }
        some _ => { return -1; }
        nil => { return 0; }
    }
    return -2;
}

fn main() -> i32 {
    // 1. Full-range u64 literals (> i64::MAX)
    let seed: u64 = 0x9E3779B97F4A7C15;
    let fnv: u64 = 0xCBF29CE484222325;
    if seed == 0 || fnv == 0 { return 1; }

    // 2. OR patterns + match guards (expr & stmt)
    if classify(2) != 10 { return 2; }
    if classify(150) != 20 { return 3; }
    if classify(50) != 30 { return 4; }
    if check_opt_guard(some 25) != 25 { return 5; }
    if check_opt_guard(some 3) != -1 { return 6; }
    if check_opt_guard(nil) != 0 { return 7; }
    let c: Color = .Blue;
    let is_rb = match c {
        .Red | .Blue => true,
        .Green => false,
    };
    if !is_rb { return 8; }

    // 3. STL-free Box<T>
    var b: Box<i32> = Box.new(42);
    if b.get() != 42 { return 9; }
    var b2 = mov b;
    if b2.get() != 42 { return 10; }
    var bs: Box<String> = Box.new(String.from("boxed"));
    if bs.get().as_str() != "boxed" { return 11; }

    // 4. Generic HashMap<K, V> (str and i32 keys + rehash)
    var m: HashMap<str, i32> = HashMap.new();
    m.set("alpha", 10);
    m.set("beta", 20);
    m.set("alpha", 99);
    if m.len() != 2 { return 12; }
    if (m.get("alpha") orelse 0) != 99 { return 13; }
    if !m.remove("beta") { return 14; }
    if m.contains("beta") { return 15; }

    var im: HashMap<i32, i64> = HashMap.new();
    for i in 0..32 {
        im.set(i, (i as i64) * 10);
    }
    if im.len() != 32 { return 16; }
    if (im.get(31) orelse -1) != 310 { return 17; }
    return 0;
}
"#;
        let t = Lexer::new("v25.cib", src).tokenize().unwrap();
        let p = Parser::new("v25.cib", src, t).parse_program().unwrap();
        TypeChecker::new("v25.cib").check_program(&p).unwrap();
        OwnershipChecker::new("v25.cib").check_program(&p).unwrap();
        OptionalChecker::new("v25.cib").check_program(&p).unwrap();
        let gen = Codegen::new("v25").generate(&p);
        let dir = std::env::temp_dir().join("cibal_v25_test");
        let _ = std::fs::create_dir_all(&dir);
        let h_path = dir.join("v25.h");
        let cpp_path = dir.join("v25.cpp");
        let bin_path = dir.join("v25_bin");
        std::fs::write(&h_path, gen.header).unwrap();
        std::fs::write(&cpp_path, gen.source).unwrap();
        let status = test_cxx_compile(std::path::Path::new(cpp_path.to_str().unwrap()), std::path::Path::new(bin_path.to_str().unwrap()), false, true).status;
        assert!(status.success(), "clang++ -Wall -Wextra -Werror failed");
        let run = std::process::Command::new(&bin_path)
            .status()
            .expect("v25_bin failed to run");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(run.success(), "v25_bin exited with {:?}", run.code());
    }
}
