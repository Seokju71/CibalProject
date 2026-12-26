use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::diag::Diagnostic;

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ty {
    Void,
    I8,
    I16,
    I32,
    I64,
    Isize,
    U8,
    U16,
    U32,
    U64,
    Usize,
    F32,
    F64,
    Bool,
    Char,
    Str,
    RawPtr,
    ExternPtr(String),
    Named(String),
    Generic(String, Vec<Ty>),
    Array(Box<Ty>, u64),
    Tuple(Vec<Ty>),
    Fn(Vec<Ty>, Box<Ty>),
    Optional(Box<Ty>),
    Result(Box<Ty>, Box<Ty>),
    TypeParam(String),
    Nil,
    /// Untyped integer literal for contextual/bidirectional inference.
    IntLit(i128),
    /// Untyped float literal for contextual/bidirectional inference.
    FloatLit(u64),
}

impl Ty {
    pub fn is_int(&self) -> bool {
        matches!(
            self,
            Ty::I8
                | Ty::I16
                | Ty::I32
                | Ty::I64
                | Ty::Isize
                | Ty::U8
                | Ty::U16
                | Ty::U32
                | Ty::U64
                | Ty::Usize
                | Ty::IntLit(_)
        )
    }

    pub fn is_float(&self) -> bool {
        matches!(self, Ty::F32 | Ty::F64 | Ty::FloatLit(_))
    }

    pub fn is_castable(&self) -> bool {
        self.is_int() || self.is_float() || matches!(self, Ty::Char | Ty::Bool)
    }

    pub fn resolve_default(&self) -> Ty {
        match self {
            Ty::IntLit(_) => Ty::I32,
            Ty::FloatLit(_) => Ty::F64,
            other => other.clone(),
        }
    }

    pub fn fits_int_literal(&self, v: i128) -> bool {
        match self {
            Ty::I8 => (i8::MIN as i128..=i8::MAX as i128).contains(&v),
            Ty::I16 => (i16::MIN as i128..=i16::MAX as i128).contains(&v),
            Ty::I32 => (i32::MIN as i128..=i32::MAX as i128).contains(&v),
            Ty::I64 | Ty::Isize => (i64::MIN as i128..=i64::MAX as i128).contains(&v),
            Ty::U8 => (0..=u8::MAX as i128).contains(&v),
            Ty::U16 => (0..=u16::MAX as i128).contains(&v),
            Ty::U32 => (0..=u32::MAX as i128).contains(&v),
            Ty::U64 | Ty::Usize => (0..=u64::MAX as i128).contains(&v),
            _ => false,
        }
    }

    pub fn display(&self) -> String {
        match self {
            Ty::Void => "void".into(),
            Ty::I8 => "i8".into(),
            Ty::I16 => "i16".into(),
            Ty::I32 | Ty::IntLit(_) => "i32".into(),
            Ty::I64 => "i64".into(),
            Ty::Isize => "isize".into(),
            Ty::U8 => "u8".into(),
            Ty::U16 => "u16".into(),
            Ty::U32 => "u32".into(),
            Ty::U64 => "u64".into(),
            Ty::Usize => "usize".into(),
            Ty::F32 => "f32".into(),
            Ty::F64 | Ty::FloatLit(_) => "f64".into(),
            Ty::Bool => "bool".into(),
            Ty::Char => "char".into(),
            Ty::Str => "str".into(),
            Ty::RawPtr => "rawptr".into(),
            Ty::ExternPtr(n) => n.clone(),
            Ty::Named(n) => n.clone(),
            Ty::Generic(n, args) => {
                let inner: Vec<String> = args.iter().map(Ty::display).collect();
                format!("{}<{}>", n, inner.join(", "))
            }
            Ty::Array(elem, n) => format!("[{}]{}", n, elem.display()),
            Ty::Tuple(elems) => {
                let parts: Vec<String> = elems.iter().map(Ty::display).collect();
                format!("({})", parts.join(", "))
            }
            Ty::Fn(ps, ret) => {
                let parts: Vec<String> = ps.iter().map(Ty::display).collect();
                format!("fn({}) -> {}", parts.join(", "), ret.display())
            }
            Ty::Optional(inner) => format!("{}?", inner.display()),
            Ty::Result(ok, err) => format!("Result<{}, {}>", ok.display(), err.display()),
            Ty::TypeParam(p) => p.clone(),
            Ty::Nil => "nil".into(),
        }
    }
}

#[derive(Debug, Clone)]
struct StructInfo {
    is_copy: bool,
    super_name: Option<String>,
    fields: HashMap<String, Ty>,
    methods: HashMap<String, FnSig>,
    span: Span,
}

#[derive(Debug, Clone)]
struct FnSig {
    #[allow(dead_code)]
    params: Vec<Ty>,
    ret: Ty,
    where_bounds: Vec<WhereBound>,
}

#[derive(Debug, Clone)]
struct Binding {
    ty: Ty,
    mutable: bool,
}

#[allow(dead_code)]
pub struct TypeChecker<'a> {
    file: &'a str,
    structs: HashMap<String, StructInfo>,
    enums: HashMap<String, HashSet<String>>,
    enum_payloads: HashMap<(String, String), Ty>,
    traits: HashMap<String, Vec<(String, FnSig)>>,
    trait_impls: HashSet<(String, String)>,
    fn_param_names: HashMap<String, Vec<String>>,
    method_param_names: HashMap<(String, String), Vec<String>>,
    fns: HashMap<String, FnSig>,
    consts: HashMap<String, Ty>,
    type_params: HashSet<String>,
    current_bounds: Vec<WhereBound>,
    imported_mods: HashMap<String, HashMap<String, Item>>,
    imported_direct: Vec<Item>,
    extern_types: HashSet<String>,
    scopes: Vec<HashMap<String, Binding>>,
    current_struct: Option<String>,
    current_ret: Ty,
    loop_depth: usize,
    warnings: Vec<Diagnostic>,
    expr_types: HashMap<u32, TypeRef>,
}

#[allow(dead_code)]
impl<'a> TypeChecker<'a> {
    pub fn new(file: &'a str) -> Self {
        Self {
            file,
            structs: HashMap::new(),
            enums: HashMap::new(),
            enum_payloads: HashMap::new(),
            traits: HashMap::new(),
            trait_impls: HashSet::new(),
            fn_param_names: HashMap::new(),
            method_param_names: HashMap::new(),
            fns: HashMap::new(),
            consts: HashMap::new(),
            type_params: HashSet::new(),
            current_bounds: Vec::new(),
            imported_mods: HashMap::new(),
            imported_direct: Vec::new(),
            extern_types: HashSet::new(),
            scopes: Vec::new(),
            current_struct: None,
            current_ret: Ty::Void,
            loop_depth: 0,
            warnings: Vec::new(),
            expr_types: HashMap::new(),
        }
    }

    pub fn take_expr_types(&mut self) -> HashMap<u32, TypeRef> {
        std::mem::take(&mut self.expr_types)
    }

    fn ty_to_type_ref(ty: &Ty, span: Span) -> Option<TypeRef> {
        let named = |name: &str| TypeRef {
            kind: TypeKind::Named {
                name: name.to_string(),
                args: vec![],
            },
            optional: false,
            span,
        };
        match ty {
            Ty::I8 => Some(named("i8")),
            Ty::I16 => Some(named("i16")),
            Ty::I32 => Some(named("i32")),
            Ty::I64 => Some(named("i64")),
            Ty::Isize => Some(named("isize")),
            Ty::U8 => Some(named("u8")),
            Ty::U16 => Some(named("u16")),
            Ty::U32 => Some(named("u32")),
            Ty::U64 => Some(named("u64")),
            Ty::Usize => Some(named("usize")),
            Ty::F32 => Some(named("f32")),
            Ty::F64 => Some(named("f64")),
            Ty::Bool => Some(named("bool")),
            Ty::Char => Some(named("char")),
            Ty::Str => Some(named("str")),
            Ty::RawPtr => Some(named("rawptr")),
            Ty::Named(n) | Ty::TypeParam(n) => Some(named(n)),
            Ty::Generic(name, args) => {
                let mut targs = Vec::with_capacity(args.len());
                for a in args {
                    targs.push(Self::ty_to_type_ref(a, span)?);
                }
                Some(TypeRef {
                    kind: TypeKind::Named {
                        name: name.clone(),
                        args: targs,
                    },
                    optional: false,
                    span,
                })
            }
            Ty::Array(elem, len) => Some(TypeRef {
                kind: TypeKind::Array {
                    elem: Box::new(Self::ty_to_type_ref(elem, span)?),
                    len: *len,
                },
                optional: false,
                span,
            }),
            Ty::Tuple(elems) => {
                let mut telems = Vec::with_capacity(elems.len());
                for e in elems {
                    telems.push(Self::ty_to_type_ref(e, span)?);
                }
                Some(TypeRef {
                    kind: TypeKind::Tuple(telems),
                    optional: false,
                    span,
                })
            }
            Ty::Optional(inner) => {
                let mut tr = Self::ty_to_type_ref(inner, span)?;
                tr.optional = true;
                Some(tr)
            }
            Ty::Result(ok_t, err_t) => Some(TypeRef {
                kind: TypeKind::Named {
                    name: "Result".into(),
                    args: vec![
                        Self::ty_to_type_ref(ok_t, span)?,
                        Self::ty_to_type_ref(err_t, span)?,
                    ],
                },
                optional: false,
                span,
            }),
            Ty::Void | Ty::Nil | Ty::IntLit(_) | Ty::FloatLit(_) | Ty::ExternPtr(_) | Ty::Fn(_, _) => None,
        }
    }

    pub fn set_imports(
        &mut self,
        mods: HashMap<String, HashMap<String, Item>>,
        direct: Vec<Item>,
    ) {
        self.imported_mods = mods;
        self.imported_direct = direct;
    }

    pub fn take_warnings(&mut self) -> Vec<Diagnostic> {
        std::mem::take(&mut self.warnings)
    }

    fn warn(&mut self, span: Span, code: &'static str, msg: impl Into<String>) {
        self.warnings
            .push(Diagnostic::warning(self.file, span.line, span.col, code, msg));
    }

    fn estimate_size(&self, ty: &Ty, depth: usize) -> usize {
        if depth > 8 {
            return 0;
        }
        match ty {
            Ty::Void => 0,
            Ty::I8 | Ty::U8 | Ty::Bool | Ty::Char => 1,
            Ty::I16 | Ty::U16 => 2,
            Ty::I32 | Ty::U32 | Ty::F32 | Ty::IntLit(_) => 4,
            Ty::I64 | Ty::U64 | Ty::Isize | Ty::Usize | Ty::F64 | Ty::FloatLit(_) | Ty::Str | Ty::RawPtr | Ty::ExternPtr(_) | Ty::Nil => 8,
            Ty::Array(elem, n) => self.estimate_size(elem, depth + 1) * (*n as usize),
            Ty::Tuple(elems) => elems.iter().map(|e| self.estimate_size(e, depth + 1)).sum(),
            Ty::Fn(_, _) => 16,
            Ty::Optional(inner) => self.estimate_size(inner, depth + 1) + 8,
            Ty::Result(ok, err) => {
                self.estimate_size(ok, depth + 1).max(self.estimate_size(err, depth + 1)) + 8
            }
            Ty::Named(n) => {
                if self.enums.contains_key(n) {
                    return 4;
                }
                let Some(info) = self.structs.get(n) else {
                    return 0;
                };
                let mut total: usize = 0;
                if let Some(parent) = &info.super_name {
                    total += self.estimate_size(&Ty::Named(parent.clone()), depth + 1);
                }
                for fty in info.fields.values() {
                    total += self.estimate_size(fty, depth + 1);
                }
                total
            }
            _ => 0,
        }
    }

    fn is_move_only_ty(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Named(name) => {
                if name == "String" {
                    return true;
                }
                if self.enums.contains_key(name) {
                    return false;
                }
                self.structs
                    .get(name)
                    .map(|info| !info.is_copy)
                    .unwrap_or(false)
            }
            Ty::Generic(name, _) if name == "Vec" || name == "Box" || name == "HashMap" => true,
            _ => false,
        }
    }

    fn maybe_warn_large_copy(&mut self, ty: &Ty, expr: &Expr) {
        if matches!(expr.kind, ExprKind::Unary { op: UnOp::Mov, .. } | ExprKind::ObjLit { .. }) {
            return;
        }
        if let Ty::Named(name) = ty {
            if let Some(info) = self.structs.get(name) {
                if info.is_copy {
                    let sz = self.estimate_size(ty, 0);
                    if sz >= 64 {
                        self.warn(
                            expr.span,
                            "W2002",
                            format!("implicit copy of large @copy struct '{}' ({} bytes)", name, sz),
                        );
                    }
                }
            }
        }
    }

    fn err(&self, span: Span, code: &'static str, msg: impl Into<String>) -> Diagnostic {
        Diagnostic::new(self.file, span.line, span.col, code, msg)
    }

    pub fn check_program(&mut self, prog: &Program) -> Result<(), Diagnostic> {
        // Pre-register built-in AllocErr enum and String type
        let mut alloc_variants = HashSet::new();
        alloc_variants.insert("OutOfMemory".to_string());
        alloc_variants.insert("Overflow".to_string());
        self.enums.insert("AllocErr".to_string(), alloc_variants);

        let mut string_methods = HashMap::new();
        string_methods.insert(
            "from".into(),
            FnSig {
                params: vec![Ty::Str],
                ret: Ty::Named("String".into()),
                where_bounds: vec![],
            },
        );
        string_methods.insert(
            "try_from".into(),
            FnSig {
                params: vec![Ty::Str],
                ret: Ty::Result(
                    Box::new(Ty::Named("String".into())),
                    Box::new(Ty::Named("AllocErr".into())),
                ),
                where_bounds: vec![],
            },
        );
        string_methods.insert("len".into(), FnSig { params: vec![], ret: Ty::Usize, where_bounds: vec![] });
        string_methods.insert("cap".into(), FnSig { params: vec![], ret: Ty::Usize, where_bounds: vec![] });
        string_methods.insert("is_empty".into(), FnSig { params: vec![], ret: Ty::Bool, where_bounds: vec![] });
        string_methods.insert("as_str".into(), FnSig { params: vec![], ret: Ty::Str, where_bounds: vec![] });
        string_methods.insert("push_str".into(), FnSig { params: vec![Ty::Str], ret: Ty::Void, where_bounds: vec![] });
        string_methods.insert(
            "try_push_str".into(),
            FnSig {
                params: vec![Ty::Str],
                ret: Ty::Result(Box::new(Ty::Bool), Box::new(Ty::Named("AllocErr".into()))),
                where_bounds: vec![],
            },
        );
        string_methods.insert("push_char".into(), FnSig { params: vec![Ty::Char], ret: Ty::Void, where_bounds: vec![] });
        string_methods.insert("clear".into(), FnSig { params: vec![], ret: Ty::Void, where_bounds: vec![] });
        self.structs.insert(
            "String".to_string(),
            StructInfo {
                is_copy: false,
                super_name: None,
                fields: HashMap::new(),
                methods: string_methods,
                span: Span::new(1, 1),
            },
        );

        let mut top_names: HashSet<String> = HashSet::new();

        // Register directly imported pub items in two passes (types before fns/consts/impls)
        // so HashMap iteration order never turns an imported struct return type into Ty::Void.
        let direct_items = self.imported_direct.clone();
        for item in &direct_items {
            match item {
                Item::ExternType { name, .. } => {
                    self.extern_types.insert(name.clone());
                }
                Item::Enum(e) => {
                    let vs = e.variants.iter().map(|v| v.name.clone()).collect();
                    self.enums.insert(e.name.clone(), vs);
                }
                Item::Struct(s) => {
                    self.structs.insert(
                        s.name.clone(),
                        StructInfo {
                            is_copy: s.is_copy,
                            super_name: s.super_name.clone(),
                            fields: HashMap::new(),
                            methods: HashMap::new(),
                            span: s.span,
                        },
                    );
                }
                _ => {}
            }
        }
        for item in &direct_items {
            match item {
                Item::ExternFn(ef) => {
                    let mut params = Vec::new();
                    for p in &ef.params {
                        if let Some(ty_ref) = &p.ty {
                            params.push(self.resolve_type(ty_ref)?);
                        }
                    }
                    let ret = match &ef.ret_ty {
                        Some(r) => self.resolve_type(r)?,
                        None => Ty::Void,
                    };
                    self.fns.insert(
                        ef.name.clone(),
                        FnSig {
                            params,
                            ret,
                            where_bounds: Vec::new(),
                        },
                    );
                }
                Item::Fn(f) => {
                    let mut params = Vec::new();
                    for p in &f.params {
                        if let Some(tr) = &p.ty {
                            params.push(self.resolve_type(tr).unwrap_or(Ty::Void));
                        }
                    }
                    let ret = f
                        .ret_ty
                        .as_ref()
                        .and_then(|r| self.resolve_type(r).ok())
                        .unwrap_or(Ty::Void);
                    self.fn_param_names
                        .insert(f.name.clone(), f.params.iter().map(|p| p.name.clone()).collect());
                    self.fns.insert(
                        f.name.clone(),
                        FnSig {
                            params,
                            ret,
                            where_bounds: f.where_bounds.clone(),
                        },
                    );
                }
                Item::Const(c) => {
                    if let Ok(ty) = self.resolve_type(&c.ty) {
                        self.consts.insert(c.name.clone(), ty);
                    }
                }
                Item::Enum(e) => {
                    let vs = e.variants.iter().map(|v| v.name.clone()).collect();
                    self.enums.insert(e.name.clone(), vs);
                }
                Item::Struct(s) => {
                    let mut fields = HashMap::new();
                    for f in &s.fields {
                        if let Ok(ty) = self.resolve_type(&f.ty) {
                            fields.insert(f.name.clone(), ty);
                        }
                    }
                    self.structs.insert(
                        s.name.clone(),
                        StructInfo {
                            is_copy: s.is_copy,
                            super_name: s.super_name.clone(),
                            fields,
                            methods: HashMap::new(),
                            span: s.span,
                        },
                    );
                }
                _ => {}
            }
        }
        for item in &direct_items {
            if let Item::Impl(imp) = item {
                for m in &imp.methods {
                    let mut params = Vec::new();
                    let mut pnames = Vec::new();
                    for p in &m.params {
                        if !matches!(p.kind, ParamKind::SelfRef | ParamKind::SelfMut) {
                            if let Some(tr) = &p.ty {
                                params.push(self.resolve_type(tr).unwrap_or(Ty::Void));
                            }
                            pnames.push(p.name.clone());
                        }
                    }
                    let ret = m
                        .ret_ty
                        .as_ref()
                        .and_then(|r| self.resolve_type(r).ok())
                        .unwrap_or(Ty::Void);
                    self.method_param_names
                        .insert((imp.target_name.clone(), m.name.clone()), pnames);
                    if let Some(info) = self.structs.get_mut(&imp.target_name) {
                        info.methods.insert(
                            m.name.clone(),
                            FnSig {
                                params,
                                ret,
                                where_bounds: m.where_bounds.clone(),
                            },
                        );
                    }
                }
            }
        }

        // Pass 1: register top-level names (structs, enums, consts, fns)
        for raw_item in &prog.items {
            let item = match raw_item {
                Item::Cfg { item, .. } => item.as_ref(),
                other => other,
            };
            match item {
                Item::Struct(s) => {
                    if !top_names.insert(s.name.clone()) {
                        return Err(self.err(
                            s.span,
                            "E1005",
                            format!("duplicate definition: '{}'", s.name),
                        ));
                    }
                    self.structs.insert(
                        s.name.clone(),
                        StructInfo {
                            is_copy: s.is_copy,
                            super_name: s.super_name.clone(),
                            fields: HashMap::new(),
                            methods: HashMap::new(),
                            span: s.span,
                        },
                    );
                }
                Item::Enum(e) => {
                    if !top_names.insert(e.name.clone()) {
                        return Err(self.err(
                            e.span,
                            "E1005",
                            format!("duplicate definition: '{}'", e.name),
                        ));
                    }
                    let variants = e.variants.iter().map(|v| v.name.clone()).collect();
                    self.enums.insert(e.name.clone(), variants);
                    for v in &e.variants {
                        if let Some(pty) = &v.payload {
                            if let Ok(resolved) = self.resolve_type(pty) {
                                self.enum_payloads
                                    .insert((e.name.clone(), v.name.clone()), resolved);
                            }
                        }
                    }
                }
                Item::Const(c) => {
                    if !top_names.insert(c.name.clone()) {
                        return Err(self.err(
                            c.span,
                            "E1005",
                            format!("duplicate definition: '{}'", c.name),
                        ));
                    }
                    self.consts.insert(c.name.clone(), Ty::Void);
                }
                Item::ExternType { name, .. } => {
                    self.extern_types.insert(name.clone());
                }
                Item::ExternStruct { name, fields: fdecls, span } => {
                    let mut fields = HashMap::new();
                    for f in fdecls {
                        if let Ok(ty) = self.resolve_type(&f.ty) {
                            fields.insert(f.name.clone(), ty);
                        }
                    }
                    self.structs.insert(
                        name.clone(),
                        StructInfo {
                            super_name: None,
                            fields,
                            methods: HashMap::new(),
                            is_copy: true,
                            span: *span,
                        },
                    );
                }
                Item::ExternFn(ef) => {
                    let mut params = Vec::new();
                    for p in &ef.params {
                        if let Some(ty_ref) = &p.ty {
                            params.push(self.resolve_type(ty_ref)?);
                        }
                    }
                    let ret = match &ef.ret_ty {
                        Some(r) => self.resolve_type(r)?,
                        None => Ty::Void,
                    };
                    self.fns.insert(
                        ef.name.clone(),
                        FnSig {
                            params,
                            ret,
                            where_bounds: Vec::new(),
                        },
                    );
                }
                Item::Fn(f) => {
                    if !top_names.insert(f.name.clone()) {
                        return Err(self.err(
                            f.span,
                            "E1005",
                            format!("duplicate definition: '{}'", f.name),
                        ));
                    }
                    if f.name == "main" {
                        let ok = matches!(
                            f.ret_ty.as_ref().map(|t| &t.kind),
                            Some(TypeKind::Named { name, args }) if name == "i32" && args.is_empty() && !f.ret_ty.as_ref().unwrap().optional
                        );
                        if !ok {
                            return Err(self.err(
                                f.span,
                                "E1004",
                                "main must have signature 'fn main() -> i32'",
                            ));
                        }
                    }
                    self.fns.insert(
                        f.name.clone(),
                        FnSig {
                            params: Vec::new(),
                            ret: Ty::Void,
                            where_bounds: Vec::new(),
                        },
                    );
                }
                Item::Trait(tr) => {
                    if !top_names.insert(tr.name.clone()) {
                        return Err(self.err(
                            tr.span,
                            "E1005",
                            format!("duplicate definition: '{}'", tr.name),
                        ));
                    }
                    self.traits.insert(tr.name.clone(), Vec::new());
                }
                Item::Test { .. } => {}
                Item::Impl(_) | Item::Import { .. } | Item::Raw(_) | Item::Link { .. } | Item::Header { .. } | Item::Cfg { .. } => {}
            }
        }

        // Pass 2: check cyclic inheritance (E4001)
        let struct_names: Vec<String> = self.structs.keys().cloned().collect();
        for name in &struct_names {
            self.check_inheritance_cycle(name)?;
        }

        // Pass 3: resolve struct fields, const types, fn signatures, impl methods
        for raw_item in &prog.items {
            let item = match raw_item {
                Item::Cfg { item, .. } => item.as_ref(),
                other => other,
            };
            match item {
                Item::ExternStruct { name, fields: fdecls, .. } => {
                    let mut fields = HashMap::new();
                    for f in fdecls {
                        fields.insert(f.name.clone(), self.resolve_type(&f.ty)?);
                    }
                    if let Some(info) = self.structs.get_mut(name) {
                        info.fields = fields;
                    }
                }
                Item::Struct(s) => {
                    self.type_params = s.type_params.iter().cloned().collect();
                    let mut fields = HashMap::new();
                    for f in &s.fields {
                        let fty = self.resolve_type(&f.ty)?;
                        if fields.insert(f.name.clone(), fty).is_some() {
                            return Err(self.err(
                                f.span,
                                "E1005",
                                format!("duplicate field '{}' in '{}'", f.name, s.name),
                            ));
                        }
                    }
                    if let Some(info) = self.structs.get_mut(&s.name) {
                        info.fields = fields;
                    }
                    self.check_where_bounds(&s.type_params, &s.where_bounds)?;
                    self.type_params.clear();
                }
                Item::Const(c) => {
                    let ty = self.resolve_type(&c.ty)?;
                    self.consts.insert(c.name.clone(), ty);
                }
                Item::Trait(tr) => {
                    let mut reqs = Vec::new();
                    for m in &tr.methods {
                        let mut params = Vec::new();
                        for p in &m.params {
                            if let Some(ty_ref) = &p.ty {
                                params.push(self.resolve_type(ty_ref)?);
                            }
                        }
                        let ret = match &m.ret_ty {
                            Some(r) => self.resolve_type(r)?,
                            None => Ty::Void,
                        };
                        reqs.push((
                            m.name.clone(),
                            FnSig {
                                params,
                                ret,
                                where_bounds: vec![],
                            },
                        ));
                    }
                    self.traits.insert(tr.name.clone(), reqs);
                }
                Item::ExternType { name, .. } => {
                    self.extern_types.insert(name.clone());
                }
                Item::ExternFn(ef) => {
                    let mut params = Vec::new();
                    for p in &ef.params {
                        if let Some(ty_ref) = &p.ty {
                            params.push(self.resolve_type(ty_ref)?);
                        }
                    }
                    let ret = match &ef.ret_ty {
                        Some(r) => self.resolve_type(r)?,
                        None => Ty::Void,
                    };
                    self.fns.insert(
                        ef.name.clone(),
                        FnSig {
                            params,
                            ret,
                            where_bounds: Vec::new(),
                        },
                    );
                }
                Item::Fn(f) => {
                    self.type_params = f.type_params.iter().cloned().collect();
                    let mut params = Vec::new();
                    for p in &f.params {
                        if let Some(ty_ref) = &p.ty {
                            params.push(self.resolve_type(ty_ref)?);
                        }
                    }
                    let ret = match &f.ret_ty {
                        Some(r) => self.resolve_type(r)?,
                        None => Ty::Void,
                    };
                    self.fn_param_names
                        .insert(f.name.clone(), f.params.iter().map(|p| p.name.clone()).collect());
                    self.fns.insert(
                        f.name.clone(),
                        FnSig {
                            params,
                            ret,
                            where_bounds: f.where_bounds.clone(),
                        },
                    );
                    self.type_params.clear();
                }
                Item::Impl(imp) => {
                    if !self.structs.contains_key(&imp.target_name) {
                        return Err(self.err(
                            imp.span,
                            "E2012",
                            format!("unknown type '{}'", imp.target_name),
                        ));
                    }
                    self.check_where_bounds(&imp.type_params, &imp.where_bounds)?;
                    self.type_params = imp.type_params.iter().cloned().collect();
                    for m in &imp.methods {
                        // E4004: method conflicts with field or method in same struct
                        {
                            let info = self.structs.get(&imp.target_name).unwrap();
                            if info.fields.contains_key(&m.name)
                                || info.methods.contains_key(&m.name)
                            {
                                return Err(self.err(
                                    m.span,
                                    "E4004",
                                    format!(
                                        "method '{}' conflicts with field or method in '{}'",
                                        m.name, imp.target_name
                                    ),
                                ));
                            }
                        }
                        let mut params = Vec::new();
                        for p in &m.params {
                            if let Some(ty_ref) = &p.ty {
                                params.push(self.resolve_type(ty_ref)?);
                            }
                        }
                        let ret = match &m.ret_ty {
                            Some(r) => self.resolve_type(r)?,
                            None => Ty::Void,
                        };
                        self.structs
                            .get_mut(&imp.target_name)
                            .unwrap()
                            .methods
                            .insert(
                                m.name.clone(),
                                FnSig {
                                    params,
                                    ret,
                                    where_bounds: m.where_bounds.clone(),
                                },
                            );
                    }
                    if let Some(tname) = &imp.trait_name {
                        let Some(reqs) = self.traits.get(tname).cloned() else {
                            return Err(self.err(
                                imp.span,
                                "E2012",
                                format!("unknown trait '{}'", tname),
                            ));
                        };
                        let info = self.structs.get(&imp.target_name).unwrap();
                        for (rm_name, rm_sig) in &reqs {
                            let Some(found_sig) = info.methods.get(rm_name) else {
                                return Err(self.err(
                                    imp.span,
                                    "E2001",
                                    format!(
                                        "struct '{}' missing required method '{}' for trait '{}'",
                                        imp.target_name, rm_name, tname
                                    ),
                                ));
                            };
                            if found_sig.ret != rm_sig.ret {
                                return Err(self.err(
                                    imp.span,
                                    "E2001",
                                    format!(
                                        "method '{}' in impl '{}' for '{}' has return type '{}', expected '{}'",
                                        rm_name,
                                        tname,
                                        imp.target_name,
                                        found_sig.ret.display(),
                                        rm_sig.ret.display()
                                    ),
                                ));
                            }
                        }
                        self.trait_impls.insert((imp.target_name.clone(), tname.clone()));
                    }
                    self.type_params.clear();
                }
                _ => {}
            }
        }

        // Pass 4: check function bodies, impl method bodies, destroy blocks
        for raw_item in &prog.items {
            let item = match raw_item {
                Item::Cfg { item, .. } => item.as_ref(),
                other => other,
            };
            match item {
                Item::Fn(f) => self.check_fn(f, None)?,
                Item::Test { body, .. } => {
                    self.current_ret = Ty::Void;
                    self.scopes.push(HashMap::new());
                    let _ = self.check_stmts_with_unreachable(&body.stmts)?;
                    self.scopes.pop();
                }
                Item::Impl(imp) => {
                    for m in &imp.methods {
                        self.check_fn(m, Some(&imp.target_name))?;
                    }
                }
                Item::ExternStruct { name, fields: fdecls, .. } => {
                    let mut fields = HashMap::new();
                    for f in fdecls {
                        fields.insert(f.name.clone(), self.resolve_type(&f.ty)?);
                    }
                    if let Some(info) = self.structs.get_mut(name) {
                        info.fields = fields;
                    }
                }
                Item::Struct(s) => {
                    if let Some(dtor) = &s.destroy {
                        self.type_params = s.type_params.iter().cloned().collect();
                        self.current_struct = Some(s.name.clone());
                        self.current_ret = Ty::Void;
                        self.scopes.clear();
                        self.scopes.push(HashMap::new());
                        self.scopes.last_mut().unwrap().insert(
                            "self".into(),
                            Binding {
                                ty: Ty::Named(s.name.clone()),
                                mutable: true,
                            },
                        );
                        self.check_block(dtor)?;
                        self.scopes.clear();
                        self.current_struct = None;
                        self.type_params.clear();
                    }
                }
                Item::Const(c) => {
                    let expected = self.consts.get(&c.name).cloned().unwrap();
                    let found = self.check_expr(&c.value, Some(&expected))?;
                    self.expect_assignable(&expected, &found, c.value.span)?;
                }
                _ => {}
            }
        }

        Ok(())
    }

    fn check_inheritance_cycle(&self, start: &str) -> Result<(), Diagnostic> {
        let mut visited: Vec<String> = vec![start.to_string()];
        let mut cur = start.to_string();
        while let Some(info) = self.structs.get(&cur) {
            let Some(parent) = &info.super_name else {
                return Ok(());
            };
            if !self.structs.contains_key(parent) {
                return Err(self.err(
                    info.span,
                    "E2012",
                    format!("unknown type '{}'", parent),
                ));
            }
            if visited.contains(parent) {
                visited.push(parent.clone());
                return Err(self.err(
                    info.span,
                    "E4001",
                    format!("cyclic inheritance: '{}'", visited.join("' -> '")),
                ));
            }
            visited.push(parent.clone());
            cur = parent.clone();
        }
        Ok(())
    }

    fn resolve_type(&self, tr: &TypeRef) -> Result<Ty, Diagnostic> {
        let base = match &tr.kind {
            TypeKind::Array { elem, len } => {
                let inner = self.resolve_type(elem)?;
                Ty::Array(Box::new(inner), *len)
            }
            TypeKind::Tuple(elems) => {
                let mut out = Vec::new();
                for e in elems {
                    out.push(self.resolve_type(e)?);
                }
                Ty::Tuple(out)
            }
            TypeKind::Named { name, args } => match name.as_str() {
                "i8" => Ty::I8,
                "i16" => Ty::I16,
                "i32" => Ty::I32,
                "i64" => Ty::I64,
                "isize" => Ty::Isize,
                "u8" => Ty::U8,
                "u16" => Ty::U16,
                "u32" => Ty::U32,
                "u64" => Ty::U64,
                "usize" => Ty::Usize,
                "f32" => Ty::F32,
                "f64" => Ty::F64,
                "bool" => Ty::Bool,
                "char" => Ty::Char,
                "str" => Ty::Str,
                "rawptr" => Ty::RawPtr,
                other if self.extern_types.contains(other) => Ty::ExternPtr(other.to_string()),
                "void" => Ty::Void,
                "Result" => {
                    if args.len() != 2 {
                        return Err(self.err(
                            tr.span,
                            "E2012",
                            "Result requires 2 type arguments",
                        ));
                    }
                    let ok = self.resolve_type(&args[0])?;
                    let er = self.resolve_type(&args[1])?;
                    Ty::Result(Box::new(ok), Box::new(er))
                }
                "Vec" => {
                    if args.len() != 1 {
                        return Err(self.err(
                            tr.span,
                            "E2001",
                            "Vec requires exactly 1 type argument: Vec<T>",
                        ));
                    }
                    let elem = self.resolve_type(&args[0])?;
                    Ty::Generic("Vec".into(), vec![elem])
                }
                "Box" => {
                    if args.len() != 1 {
                        return Err(self.err(
                            tr.span,
                            "E2001",
                            "Box requires exactly 1 type argument: Box<T>",
                        ));
                    }
                    let elem = self.resolve_type(&args[0])?;
                    Ty::Generic("Box".into(), vec![elem])
                }
                "HashMap" => {
                    if args.len() != 2 {
                        return Err(self.err(
                            tr.span,
                            "E2001",
                            "HashMap requires exactly 2 type arguments: HashMap<K, V>",
                        ));
                    }
                    let k = self.resolve_type(&args[0])?;
                    let v = self.resolve_type(&args[1])?;
                    Ty::Generic("HashMap".into(), vec![k, v])
                }
                "Span" => {
                    if args.len() != 1 {
                        return Err(self.err(
                            tr.span,
                            "E2001",
                            "Span requires exactly 1 type argument: Span<T>",
                        ));
                    }
                    let elem = self.resolve_type(&args[0])?;
                    Ty::Generic("Span".into(), vec![elem])
                }
                other if self.type_params.contains(other) => Ty::TypeParam(other.to_string()),
                other if self.structs.contains_key(other) || self.enums.contains_key(other) => {
                    if args.is_empty() {
                        Ty::Named(other.to_string())
                    } else {
                        let mut rargs = Vec::new();
                        for a in args {
                            rargs.push(self.resolve_type(a)?);
                        }
                        Ty::Generic(other.to_string(), rargs)
                    }
                }
                other => {
                    return Err(self.err(
                        tr.span,
                        "E2012",
                        format!("unknown type '{}'", other),
                    ));
                }
            },
        };
        if tr.optional {
            Ok(Ty::Optional(Box::new(base)))
        } else {
            Ok(base)
        }
    }

    fn check_where_bounds(
        &self,
        type_params: &[String],
        bounds: &[WhereBound],
    ) -> Result<(), Diagnostic> {
        for b in bounds {
            if !type_params.contains(&b.param) {
                return Err(self.err(
                    b.span,
                    "E2012",
                    format!("unknown type parameter '{}' in where clause", b.param),
                ));
            }
        }
        Ok(())
    }

    fn check_stmts_with_unreachable(&mut self, stmts: &[Stmt]) -> Result<bool, Diagnostic> {
        let mut terminated = false;
        let mut warned = false;
        for stmt in stmts {
            if terminated && !warned {
                let sp = match stmt {
                    Stmt::Let { span, .. }
                    | Stmt::LetTuple { span, .. }
                    | Stmt::LetOrElse { span, .. }
                    | Stmt::LetElseErr { span, .. }
                    | Stmt::Borrow { span, .. }
                    | Stmt::Assign { span, .. }
                    | Stmt::Return { span, .. }
                    | Stmt::Break(span)
                    | Stmt::Continue(span)
                    | Stmt::If { span, .. }
                    | Stmt::IfLet { span, .. }
                    | Stmt::While { span, .. }
                    | Stmt::For { span, .. }
                    | Stmt::ForEach { span, .. }
                    | Stmt::Defer { span, .. }
                    | Stmt::Match { span, .. } => *span,
                    Stmt::Block(b) => b.span,
                    Stmt::Expr(e) => e.span,
                    Stmt::Raw(r) => r.span,
                };
                self.warn(
                    sp,
                    "W2003",
                    "unreachable statement after return/break/continue",
                );
                warned = true;
            }
            if let Stmt::Block(b) = stmt {
                self.scopes.push(HashMap::new());
                let block_term = self.check_stmts_with_unreachable(&b.stmts)?;
                self.scopes.pop();
                if block_term {
                    terminated = true;
                }
            } else {
                self.check_stmt(stmt)?;
                if matches!(
                    stmt,
                    Stmt::Return { .. } | Stmt::Break(_) | Stmt::Continue(_)
                ) {
                    terminated = true;
                }
            }
        }
        Ok(terminated)
    }

    fn check_fn(&mut self, f: &FnDecl, owner: Option<&str>) -> Result<(), Diagnostic> {
        self.check_where_bounds(&f.type_params, &f.where_bounds)?;
        self.type_params = f.type_params.iter().cloned().collect();
        self.current_bounds = f.where_bounds.clone();
        self.current_struct = owner.map(|s| s.to_string());
        let mut seen_default = false;
        for p in &f.params {
            if p.default_val.is_some() {
                seen_default = true;
            } else if seen_default && !matches!(p.kind, ParamKind::SelfRef | ParamKind::SelfMut) {
                return Err(self.err(
                    p.span,
                    "E1002",
                    format!("parameter '{}' after a default parameter must also have a default", p.name),
                ));
            }
            if let (Some(def), Some(pty_ref)) = (&p.default_val, &p.ty) {
                let pty = self.resolve_type(pty_ref)?;
                let dt = self.check_expr(def, Some(&pty))?.resolve_default();
                self.expect_assignable(&pty, &dt, def.span)?;
            }
        }
        self.current_ret = match &f.ret_ty {
            Some(r) => self.resolve_type(r)?,
            None => Ty::Void,
        };
        self.scopes.clear();
        let mut fn_scope = HashMap::new();
        for p in &f.params {
            let (ty, mutable) = match p.kind {
                ParamKind::SelfRef => (Ty::Named(owner.unwrap_or("").into()), false),
                ParamKind::SelfMut => (Ty::Named(owner.unwrap_or("").into()), true),
                ParamKind::Value => (self.resolve_type(p.ty.as_ref().unwrap())?, false),
                ParamKind::Brw => (self.resolve_type(p.ty.as_ref().unwrap())?, false),
                ParamKind::Mut => (self.resolve_type(p.ty.as_ref().unwrap())?, true),
            };
            if fn_scope.insert(p.name.clone(), Binding { ty, mutable }).is_some() {
                return Err(self.err(
                    p.span,
                    "E3001",
                    format!("shadowing is not allowed: '{}'", p.name),
                ));
            }
        }
        self.scopes.push(fn_scope);
        self.check_stmts_with_unreachable(&f.body.stmts)?;
        self.scopes.clear();
        self.current_struct = None;
        self.type_params.clear();
        self.current_bounds.clear();
        Ok(())
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
        for scope in self.scopes.iter().rev() {
            if let Some(b) = scope.get(name) {
                return Some(b);
            }
        }
        None
    }

    fn insert_binding(
        &mut self,
        name: &str,
        ty: Ty,
        mutable: bool,
        span: Span,
    ) -> Result<(), Diagnostic> {
        if self.lookup(name).is_some() {
            return Err(self.err(
                span,
                "E3001",
                format!("shadowing is not allowed: '{}'", name),
            ));
        }
        let scope = self.scopes.last_mut().unwrap();
        scope.insert(name.to_string(), Binding { ty, mutable });
        Ok(())
    }

    fn check_block(&mut self, block: &Block) -> Result<(), Diagnostic> {
        self.scopes.push(HashMap::new());
        self.check_stmts_with_unreachable(&block.stmts)?;
        self.scopes.pop();
        Ok(())
    }

    fn check_stmt(&mut self, stmt: &Stmt) -> Result<(), Diagnostic> {
        match stmt {
            Stmt::Let {
                is_var,
                name,
                ty,
                init,
                span,
            } => {
                let final_ty = if let Some(ty_ref) = ty {
                    let expected = self.resolve_type(ty_ref)?;
                    let found = self.check_expr(init, Some(&expected))?;
                    self.expect_assignable(&expected, &found, init.span)?;
                    expected
                } else {
                    self.check_expr(init, None)?.resolve_default()
                };
                if !is_var && name == "_" {
                    // Explicit discard: do not insert binding into scope
                } else {
                    if self.is_move_only_ty(&final_ty)
                        && matches!(init.kind, ExprKind::Ident(_) | ExprKind::Field { .. })
                    {
                        return Err(self.err(
                            init.span,
                            "E3007",
                            format!(
                                "move-only type '{}' requires explicit 'mov' on binding",
                                final_ty.display()
                            ),
                        ));
                    }
                    self.maybe_warn_large_copy(&final_ty, init);
                    self.insert_binding(name, final_ty, *is_var, *span)?;
                }
            }
            Stmt::LetTuple {
                is_var,
                names,
                init,
                span,
            } => {
                let it = self.check_expr(init, None)?.resolve_default();
                let elems = match it {
                    Ty::Tuple(es) => es,
                    other => {
                        return Err(self.err(
                            *span,
                            "E2001",
                            format!("tuple destructuring requires a tuple, found '{}'", other.display()),
                        ));
                    }
                };
                if elems.len() != names.len() {
                    return Err(self.err(
                        *span,
                        "E2001",
                        format!(
                            "tuple destructuring has {} bindings, but value has {} elements",
                            names.len(),
                            elems.len()
                        ),
                    ));
                }
                for (n, et) in names.iter().zip(elems.into_iter()) {
                    if n != "_" {
                        self.insert_binding(n, et, *is_var, *span)?;
                    }
                }
            }
            Stmt::LetOrElse {
                is_var,
                name,
                ty,
                value,
                diverge,
                span,
            } => {
                let vt = self.check_expr(value, None)?.resolve_default();
                let inner = match vt {
                    Ty::Optional(t) => *t,
                    Ty::Result(ok, _) => *ok,
                    other => {
                        return Err(self.err(
                            *span,
                            "E2004",
                            format!(
                                "orelse requires an optional or Result value, found '{}'",
                                other.display()
                            ),
                        ));
                    }
                };
                self.check_stmt(diverge)?;
                let final_ty = if let Some(ty_ref) = ty {
                    let expected = self.resolve_type(ty_ref)?;
                    self.expect_assignable(&expected, &inner, *span)?;
                    expected
                } else {
                    inner
                };
                if !is_var && name == "_" {
                } else {
                    self.insert_binding(name, final_ty, *is_var, *span)?;
                }
            }
            Stmt::LetElseErr {
                is_var,
                name,
                ty,
                value,
                err_name,
                body,
                span,
            } => {
                let vt = self.check_expr(value, None)?.resolve_default();
                let (ok_ty, err_ty) = match vt {
                    Ty::Result(ok, err) => (*ok, *err),
                    other => {
                        return Err(self.err(
                            *span,
                            "E2006",
                            format!(
                                "'else err' requires a Result<T, E> value, found '{}'",
                                other.display()
                            ),
                        ));
                    }
                };
                self.scopes.push(HashMap::new());
                if err_name != "_" {
                    self.insert_binding(err_name, err_ty, false, *span)?;
                }
                let diverges = self.check_stmts_with_unreachable(&body.stmts)?;
                self.scopes.pop();
                if !diverges {
                    return Err(self.err(
                        *span,
                        "E2001",
                        "'else err' block must diverge with return, break, or continue",
                    ));
                }
                let final_ty = if let Some(ty_ref) = ty {
                    let expected = self.resolve_type(ty_ref)?;
                    self.expect_assignable(&expected, &ok_ty, *span)?;
                    expected
                } else {
                    ok_ty
                };
                if !is_var && name == "_" {
                } else {
                    self.insert_binding(name, final_ty, *is_var, *span)?;
                }
            }
            Stmt::Borrow {
                is_mut,
                name,
                init,
                span,
            } => {
                let ty = self.check_expr(init, None)?.resolve_default();
                self.insert_binding(name, ty, *is_mut, *span)?;
            }
            Stmt::Assign { target, value, span } => {
                if let ExprKind::Ident(name) = &target.kind {
                    let Some(b) = self.lookup(name).cloned() else {
                        return Err(self.err(
                            target.span,
                            "E3003",
                            format!("undeclared identifier '{}'", name),
                        ));
                    };
                    if !b.mutable {
                        return Err(self.err(
                            *span,
                            "E3002",
                            format!("let binding '{}' cannot be reassigned", name),
                        ));
                    }
                    let found = self.check_expr(value, Some(&b.ty))?;
                    self.expect_assignable(&b.ty, &found, value.span)?;
                    if self.is_move_only_ty(&b.ty)
                        && matches!(value.kind, ExprKind::Ident(_) | ExprKind::Field { .. })
                    {
                        return Err(self.err(
                            value.span,
                            "E3007",
                            format!(
                                "move-only type '{}' requires explicit 'mov' on assignment",
                                b.ty.display()
                            ),
                        ));
                    }
                } else {
                    let lhs_ty = self.check_expr(target, None)?;
                    let rhs_ty = self.check_expr(value, Some(&lhs_ty))?;
                    self.expect_assignable(&lhs_ty, &rhs_ty, value.span)?;
                }
            }
            Stmt::Expr(expr) => {
                let ty = self.check_expr(expr, None)?.resolve_default();
                if ty != Ty::Void
                    && matches!(
                        expr.kind,
                        ExprKind::Call { .. } | ExprKind::SuperCall { .. } | ExprKind::RawExpr(_)
                    )
                {
                    self.warn(
                        expr.span,
                        "W2001",
                        format!(
                            "unused return value of type '{}'; use 'let _ = ...;' to discard",
                            ty.display()
                        ),
                    );
                }
            }
            Stmt::Return { value, span } => {
                let expected = self.current_ret.clone();
                if let Some(expr) = value {
                    let found = self.check_expr(expr, Some(&expected))?;
                    self.expect_assignable(&expected, &found, expr.span)?;
                    if self.is_move_only_ty(&found) {
                        if let ExprKind::Ident(name) = &expr.kind {
                            if let Some(b) = self.lookup(name) {
                                if !b.mutable {
                                    return Err(self.err(
                                        expr.span,
                                        "E3007",
                                        format!(
                                            "cannot return immutable 'let' binding '{}' of move-only type '{}'; declare it with 'var'",
                                            name,
                                            found.display()
                                        ),
                                    ));
                                }
                            }
                        }
                    }
                    self.maybe_warn_large_copy(&expected, expr);
                } else if expected != Ty::Void {
                    return Err(self.err(
                        *span,
                        "E2001",
                        format!("expected '{}', found 'void'", expected.display()),
                    ));
                }
            }
            Stmt::Break(_) | Stmt::Continue(_) => {}
            Stmt::If {
                cond,
                then_block,
                else_block,
                ..
            } => {
                let ct = self.check_expr(cond, Some(&Ty::Bool))?.resolve_default();
                if ct != Ty::Bool {
                    return Err(self.err(
                        cond.span,
                        "E2002",
                        format!("condition must be 'bool', found '{}'", ct.display()),
                    ));
                }
                self.check_block(then_block)?;
                if let Some(eb) = else_block {
                    self.check_block(eb)?;
                }
            }
            Stmt::IfLet {
                is_mut,
                kind,
                name,
                value,
                body,
                span,
            } => {
                let vt = self.check_expr(value, None)?;
                let inner = match (kind, vt) {
                    (IfLetKind::Optional, Ty::Optional(t)) => *t,
                    (IfLetKind::Ok, Ty::Result(ok, _)) => *ok,
                    (IfLetKind::Err, Ty::Result(_, er)) => *er,
                    (IfLetKind::Optional, other) => {
                        return Err(self.err(
                            *span,
                            "E2004",
                            format!("if let requires an optional value, found '{}'", other.display()),
                        ));
                    }
                    (IfLetKind::Ok | IfLetKind::Err, other) => {
                        return Err(self.err(
                            *span,
                            "E2006",
                            format!("if let ok/err requires a Result value, found '{}'", other.display()),
                        ));
                    }
                };
                self.scopes.push(HashMap::new());
                self.insert_binding(name, inner, *is_mut, *span)?;
                for s in &body.stmts {
                    self.check_stmt(s)?;
                }
                self.scopes.pop();
            }
            Stmt::While { cond, body, .. } => {
                let ct = self.check_expr(cond, Some(&Ty::Bool))?.resolve_default();
                if ct != Ty::Bool {
                    return Err(self.err(
                        cond.span,
                        "E2002",
                        format!("condition must be 'bool', found '{}'", ct.display()),
                    ));
                }
                self.loop_depth += 1;
                self.check_block(body)?;
                self.loop_depth -= 1;
            }
            Stmt::For {
                var,
                start,
                end,
                body,
                span,
                ..
            } => {
                let st = self.check_expr(start, Some(&Ty::I32))?.resolve_default();
                if st != Ty::I32 {
                    return Err(self.err(
                        start.span,
                        "E2011",
                        format!("range endpoint must be 'i32', found '{}'", st.display()),
                    ));
                }
                let et = self.check_expr(end, Some(&Ty::I32))?.resolve_default();
                if et != Ty::I32 {
                    return Err(self.err(
                        end.span,
                        "E2011",
                        format!("range endpoint must be 'i32', found '{}'", et.display()),
                    ));
                }
                self.loop_depth += 1;
                self.scopes.push(HashMap::new());
                if var != "_" {
                    self.insert_binding(var, Ty::I32, false, *span)?;
                }
                for s in &body.stmts {
                    self.check_stmt(s)?;
                }
                self.scopes.pop();
                self.loop_depth -= 1;
            }
            Stmt::ForEach {
                index_var,
                is_mut,
                var,
                iter,
                body,
                span,
            } => {
                let it = self.check_expr(iter, None)?.resolve_default();
                let elem_ty = match it {
                    Ty::Array(elem, _) => (*elem).clone(),
                    Ty::Generic(ref name, ref args)
                        if (name == "Vec" || name == "Span") && args.len() == 1 =>
                    {
                        args[0].clone()
                    }
                    other => {
                        return Err(self.err(
                            iter.span,
                            "E2001",
                            format!(
                                "for-in expects an array or Vec<T>, found '{}'",
                                other.display()
                            ),
                        ));
                    }
                };
                self.loop_depth += 1;
                self.scopes.push(HashMap::new());
                if let Some(iv) = index_var {
                    if iv != "_" {
                        self.insert_binding(iv, Ty::Usize, false, *span)?;
                    }
                }
                if var != "_" {
                    self.insert_binding(var, elem_ty, *is_mut, *span)?;
                }
                for s in &body.stmts {
                    self.check_stmt(s)?;
                }
                self.scopes.pop();
                self.loop_depth -= 1;
            }
            Stmt::Defer { body, .. } => {
                self.check_block(body)?;
            }
            Stmt::Match { value, arms, span } => {
                let vt = self.check_expr(value, None)?.resolve_default();
                for arm in arms {
                    self.scopes.push(HashMap::new());
                    match &arm.pat {
                        MatchPat::Wildcard => {}
                        MatchPat::Nil => {
                            if !matches!(vt, Ty::Optional(_)) {
                                return Err(self.err(
                                    arm.span,
                                    "E2004",
                                    format!("match pattern 'nil' requires optional, found '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::Some(name) => {
                            if let Ty::Optional(inner) = &vt {
                                self.insert_binding(name, (**inner).clone(), false, arm.span)?;
                            } else {
                                return Err(self.err(
                                    arm.span,
                                    "E2004",
                                    format!("match pattern 'some' requires optional, found '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::Ok(name) => {
                            if let Ty::Result(ok, _) = &vt {
                                self.insert_binding(name, (**ok).clone(), false, arm.span)?;
                            } else {
                                return Err(self.err(
                                    arm.span,
                                    "E2006",
                                    format!("match pattern 'ok' requires Result, found '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::Err(name) => {
                            if let Ty::Result(_, er) = &vt {
                                self.insert_binding(name, (**er).clone(), false, arm.span)?;
                            } else {
                                return Err(self.err(
                                    arm.span,
                                    "E2006",
                                    format!("match pattern 'err' requires Result, found '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::DotEnum(variant) => {
                            if let Ty::Named(ename) = &vt {
                                if let Some(variants) = self.enums.get(ename) {
                                    if !variants.contains(variant) {
                                        return Err(self.err(
                                            arm.span,
                                            "E2001",
                                            format!("enum '{}' has no variant '{}'", ename, variant),
                                        ));
                                    }
                                } else {
                                    return Err(self.err(
                                        arm.span,
                                        "E2001",
                                        format!("match pattern '.{}' requires enum, found '{}'", variant, vt.display()),
                                    ));
                                }
                            } else {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("match pattern '.{}' requires enum, found '{}'", variant, vt.display()),
                                ));
                            }
                        }
                        MatchPat::QualEnum { enum_name, variant } => {
                            let expected = Ty::Named(enum_name.clone());
                            if vt != expected {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("expected '{}', found '{}'", vt.display(), expected.display()),
                                ));
                            }
                            if let Some(variants) = self.enums.get(enum_name) {
                                if !variants.contains(variant) {
                                    return Err(self.err(
                                        arm.span,
                                        "E2001",
                                        format!("enum '{}' has no variant '{}'", enum_name, variant),
                                    ));
                                }
                            }
                        }
                        MatchPat::EnumPayload {
                            enum_name,
                            variant,
                            binding,
                        } => {
                            let ename = if let Some(en) = enum_name {
                                let exp_e = Ty::Named(en.clone());
                                if vt != exp_e {
                                    return Err(self.err(
                                        arm.span,
                                        "E2001",
                                        format!("expected '{}', found '{}'", vt.display(), exp_e.display()),
                                    ));
                                }
                                en.clone()
                            } else if let Ty::Named(en) = &vt {
                                en.clone()
                            } else {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("match pattern '.{}' requires enum, found '{}'", variant, vt.display()),
                                ));
                            };
                            let Some(pty) = self.enum_payloads.get(&(ename.clone(), variant.clone())).cloned() else {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("enum '{}' variant '{}' has no payload", ename, variant),
                                ));
                            };
                            if binding != "_" {
                                self.insert_binding(binding, pty, false, arm.span)?;
                            }
                        }
                        MatchPat::Int(v) => {
                            if !vt.is_int() || !vt.fits_int_literal(*v) {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("integer pattern '{}' does not match '{}'", v, vt.display()),
                                ));
                            }
                        }
                        MatchPat::Bool(_) => {
                            if vt != Ty::Bool {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("bool pattern does not match '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::Char(_) => {
                            if vt != Ty::Char {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("char pattern does not match '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::Or(pats) => {
                            self.check_or_pat(pats, &vt, arm.span)?;
                        }
                    }
                    if let Some(g) = &arm.guard {
                        let gt = self.check_expr(g, Some(&Ty::Bool))?;
                        if gt != Ty::Bool {
                            return Err(self.err(
                                g.span,
                                "E2002",
                                format!("match guard must be 'bool', found '{}'", gt.display()),
                            ));
                        }
                    }
                    let _ = span;
                    for s in &arm.body.stmts {
                        self.check_stmt(s)?;
                    }
                    self.scopes.pop();
                }
            }
            Stmt::Block(b) => {
                self.check_block(b)?;
            }
            Stmt::Raw(_) => {}
        }
        Ok(())
    }

    fn expect_assignable(&self, expected: &Ty, found: &Ty, span: Span) -> Result<(), Diagnostic> {
        if expected == found {
            return Ok(());
        }
        match (expected, found) {
            (exp, Ty::IntLit(v)) if exp.is_int() && !matches!(exp, Ty::IntLit(_)) => {
                if !exp.fits_int_literal(*v) {
                    return Err(self.err(
                        span,
                        "E2010",
                        format!("literal '{}' not representable in '{}'", v, exp.display()),
                    ));
                }
                Ok(())
            }
            (Ty::F32 | Ty::F64, Ty::FloatLit(_)) => Ok(()),
            (Ty::Optional(_), Ty::Nil) | (Ty::RawPtr, Ty::Nil) | (Ty::ExternPtr(_), Ty::Nil) => Ok(()),
            (Ty::IntLit(_), Ty::IntLit(_)) | (Ty::FloatLit(_), Ty::FloatLit(_)) => Ok(()),
            (Ty::TypeParam(_), _) | (_, Ty::TypeParam(_)) => Ok(()),
            _ => Err(self.err(
                span,
                "E2001",
                format!(
                    "expected '{}', found '{}'",
                    expected.display(),
                    found.display()
                ),
            )),
        }
    }

    fn check_or_pat(&mut self, pats: &[MatchPat], vt: &Ty, span: Span) -> Result<(), Diagnostic> {
        for p in pats {
            match p {
                MatchPat::Wildcard => {}
                MatchPat::Nil => {
                    if !matches!(vt, Ty::Optional(_)) {
                        return Err(self.err(
                            span,
                            "E2004",
                            format!("match pattern 'nil' requires optional, found '{}'", vt.display()),
                        ));
                    }
                }
                MatchPat::DotEnum(variant) => {
                    if let Ty::Named(ename) = vt {
                        if let Some(variants) = self.enums.get(ename) {
                            if !variants.contains(variant) {
                                return Err(self.err(
                                    span,
                                    "E2001",
                                    format!("enum '{}' has no variant '{}'", ename, variant),
                                ));
                            }
                        }
                    } else {
                        return Err(self.err(
                            span,
                            "E2001",
                            format!("match pattern '.{}' requires enum, found '{}'", variant, vt.display()),
                        ));
                    }
                }
                MatchPat::QualEnum { enum_name, variant } => {
                    let expected = Ty::Named(enum_name.clone());
                    if *vt != expected {
                        return Err(self.err(
                            span,
                            "E2001",
                            format!("expected '{}', found '{}'", vt.display(), expected.display()),
                        ));
                    }
                    if let Some(variants) = self.enums.get(enum_name) {
                        if !variants.contains(variant) {
                            return Err(self.err(
                                span,
                                "E2001",
                                format!("enum '{}' has no variant '{}'", enum_name, variant),
                            ));
                        }
                    }
                }
                MatchPat::Int(n) => {
                    if !vt.is_int() || !vt.fits_int_literal(*n) {
                        return Err(self.err(
                            span,
                            "E2001",
                            format!("integer pattern '{}' does not match '{}'", n, vt.display()),
                        ));
                    }
                }
                MatchPat::Bool(_) => {
                    if *vt != Ty::Bool {
                        return Err(self.err(
                            span,
                            "E2001",
                            format!("bool pattern does not match '{}'", vt.display()),
                        ));
                    }
                }
                MatchPat::Char(_) => {
                    if *vt != Ty::Char {
                        return Err(self.err(
                            span,
                            "E2001",
                            format!("char pattern does not match '{}'", vt.display()),
                        ));
                    }
                }
                MatchPat::Or(inner) => self.check_or_pat(inner, vt, span)?,
                MatchPat::Some(_) | MatchPat::Ok(_) | MatchPat::Err(_) | MatchPat::EnumPayload { .. } => {
                    return Err(self.err(
                        span,
                        "E1002",
                        "bindings are not allowed inside OR ('|') match patterns",
                    ));
                }
            }
        }
        Ok(())
    }

    fn check_expr(&mut self, expr: &Expr, expected: Option<&Ty>) -> Result<Ty, Diagnostic> {
        let ty = self.check_expr_inner(expr, expected)?;
        if expr.id != 0 {
            if let Some(tr) = Self::ty_to_type_ref(&ty, expr.span) {
                self.expr_types.insert(expr.id, tr);
            }
        }
        Ok(ty)
    }

    fn check_expr_inner(&mut self, expr: &Expr, expected: Option<&Ty>) -> Result<Ty, Diagnostic> {
        match &expr.kind {
            ExprKind::Int(v) => {
                if let Some(exp) = expected {
                    if exp.is_int() && !matches!(exp, Ty::IntLit(_)) {
                        if !exp.fits_int_literal(*v) {
                            return Err(self.err(
                                expr.span,
                                "E2010",
                                format!("literal '{}' not representable in '{}'", v, exp.display()),
                            ));
                        }
                        return Ok(exp.clone());
                    }
                }
                Ok(Ty::IntLit(*v))
            }
            ExprKind::Float(f) => {
                if matches!(expected, Some(Ty::F32)) {
                    return Ok(Ty::F32);
                }
                Ok(Ty::FloatLit(f.to_bits()))
            }
            ExprKind::Char(_) => Ok(Ty::Char),
            ExprKind::Str(_) => Ok(Ty::Str),
            ExprKind::FStr(parts) => {
                for p in parts {
                    if let InterpPart::Expr(e) = p {
                        let t = self.check_expr(e, None)?.resolve_default();
                        let ok = t.is_int()
                            || t.is_float()
                            || matches!(t, Ty::Bool | Ty::Char | Ty::Str)
                            || matches!(&t, Ty::Named(n) if n == "String");
                        if !ok {
                            return Err(self.err(
                                e.span,
                                "E2001",
                                format!("type '{}' cannot be formatted in interpolated string", t.display()),
                            ));
                        }
                    }
                }
                Ok(Ty::Named("String".into()))
            }
            ExprKind::Bool(_) => Ok(Ty::Bool),
            ExprKind::Nil => Ok(expected.cloned().unwrap_or(Ty::Nil)),
            ExprKind::Ident(name) => {
                if let Some(b) = self.lookup(name) {
                    return Ok(b.ty.clone());
                }
                if let Some(ct) = self.consts.get(name) {
                    return Ok(ct.clone());
                }
                if self.imported_mods.contains_key(name) {
                    return Ok(Ty::Named(format!("__mod_{}", name)));
                }
                if self.enums.contains_key(name)
                    || name == "String"
                    || name == "Vec"
                    || name == "Box"
                    || name == "HashMap"
                {
                    return Ok(Ty::Named(name.clone()));
                }
                if let Some(sig) = self.fns.get(name) {
                    return Ok(Ty::Fn(sig.params.clone(), Box::new(sig.ret.clone())));
                }
                Err(self.err(
                    expr.span,
                    "E3003",
                    format!("undeclared identifier '{}'", name),
                ))
            }
            ExprKind::Unary { op, expr: inner } => match op {
                UnOp::Not => {
                    let t = self.check_expr(inner, Some(&Ty::Bool))?.resolve_default();
                    if t != Ty::Bool {
                        return Err(self.err(
                            expr.span,
                            "E2001",
                            format!("expected 'bool', found '{}'", t.display()),
                        ));
                    }
                    Ok(Ty::Bool)
                }
                UnOp::Neg => self.check_expr(inner, expected),
                UnOp::Mov => self.check_expr(inner, expected),
                UnOp::Some => {
                    let inner_exp = match expected {
                        Some(Ty::Optional(t)) => Some(t.as_ref()),
                        _ => None,
                    };
                    let t = self.check_expr(inner, inner_exp)?.resolve_default();
                    Ok(Ty::Optional(Box::new(t)))
                }
                UnOp::Ok => {
                    if let Some(Ty::Result(ok_ty, er_ty)) = expected {
                        let t = self.check_expr(inner, Some(ok_ty))?;
                        self.expect_assignable(ok_ty, &t, inner.span)?;
                        return Ok(Ty::Result(ok_ty.clone(), er_ty.clone()));
                    }
                    let t = self.check_expr(inner, None)?.resolve_default();
                    Ok(Ty::Result(Box::new(t), Box::new(Ty::I32)))
                }
                UnOp::Err => {
                    if let Some(Ty::Result(ok_ty, er_ty)) = expected {
                        let t = self.check_expr(inner, Some(er_ty))?;
                        self.expect_assignable(er_ty, &t, inner.span)?;
                        return Ok(Ty::Result(ok_ty.clone(), er_ty.clone()));
                    }
                    let t = self.check_expr(inner, None)?.resolve_default();
                    Ok(Ty::Result(Box::new(Ty::I32), Box::new(t)))
                }
            },
            ExprKind::Binary { op, lhs, rhs } => {
                let (lt, rt) = if matches!(lhs.kind, ExprKind::DotEnum(_)) {
                    let rt = self.check_expr(rhs, None)?;
                    let lt = self.check_expr(lhs, Some(&rt))?;
                    (lt, rt)
                } else {
                    let lt = self.check_expr(lhs, None)?;
                    let rt = self.check_expr(rhs, Some(&lt))?;
                    (lt, rt)
                };
                let common = match (&lt, &rt) {
                    (Ty::IntLit(_), r) if r.is_int() && !matches!(r, Ty::IntLit(_)) => {
                        self.expect_assignable(r, &lt, lhs.span)?;
                        r.clone()
                    }
                    (l, Ty::IntLit(_)) if l.is_int() && !matches!(l, Ty::IntLit(_)) => {
                        self.expect_assignable(l, &rt, rhs.span)?;
                        l.clone()
                    }
                    (Ty::FloatLit(_), Ty::F32) | (Ty::F32, Ty::FloatLit(_)) => Ty::F32,
                    (Ty::FloatLit(_), Ty::F64) | (Ty::F64, Ty::FloatLit(_)) => Ty::F64,
                    (Ty::IntLit(_), Ty::IntLit(_)) => Ty::I32,
                    (Ty::FloatLit(_), Ty::FloatLit(_)) => Ty::F64,
                    (l, r) if l == r => l.resolve_default(),
                    (l, r) => {
                        return Err(self.err(
                            expr.span,
                            "E2001",
                            format!("expected '{}', found '{}'", l.display(), r.display()),
                        ));
                    }
                };
                if op.is_comparison() || matches!(op, BinOp::And | BinOp::Or) {
                    Ok(Ty::Bool)
                } else {
                    Ok(common)
                }
            }
            ExprKind::InRange { value, start, end } => {
                let vt = self.check_expr(value, None)?;
                let st = self.check_expr(start, Some(&vt))?;
                let et = self.check_expr(end, Some(&vt))?;
                let vr = vt.resolve_default();
                let sr = st.resolve_default();
                let er = et.resolve_default();
                if !vr.is_int() || !sr.is_int() || !er.is_int() {
                    return Err(self.err(
                        expr.span,
                        "E2001",
                        format!(
                            "range membership requires integer operands, found '{}', '{}', '{}'",
                            vr.display(),
                            sr.display(),
                            er.display()
                        ),
                    ));
                }
                if vr != sr || vr != er {
                    return Err(self.err(
                        expr.span,
                        "E2001",
                        format!(
                            "expected '{}', found '{}' / '{}'",
                            vr.display(),
                            sr.display(),
                            er.display()
                        ),
                    ));
                }
                Ok(Ty::Bool)
            }
            ExprKind::DotEnum(variant) => {
                let Some(Ty::Named(ename)) = expected else {
                    return Err(self.err(
                        expr.span,
                        "E2001",
                        format!("cannot infer enum type for '.{}'", variant),
                    ));
                };
                let Some(variants) = self.enums.get(ename) else {
                    return Err(self.err(
                        expr.span,
                        "E2001",
                        format!("expected enum type for '.{}', found '{}'", variant, ename),
                    ));
                };
                if !variants.contains(variant) {
                    return Err(self.err(
                        expr.span,
                        "E2001",
                        format!("enum '{}' has no variant '{}'", ename, variant),
                    ));
                }
                Ok(Ty::Named(ename.clone()))
            }
            ExprKind::Match { value, arms } => {
                let vt = self.check_expr(value, None)?.resolve_default();
                let mut result_ty: Option<Ty> = expected.cloned();
                for arm in arms {
                    self.scopes.push(HashMap::new());
                    match &arm.pat {
                        MatchPat::Wildcard => {}
                        MatchPat::Nil => {
                            if !matches!(vt, Ty::Optional(_)) {
                                return Err(self.err(
                                    arm.span,
                                    "E2004",
                                    format!("match pattern 'nil' requires optional, found '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::Some(name) => {
                            if let Ty::Optional(inner) = &vt {
                                self.insert_binding(name, (**inner).clone(), false, arm.span)?;
                            } else {
                                return Err(self.err(
                                    arm.span,
                                    "E2004",
                                    format!("match pattern 'some' requires optional, found '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::Ok(name) => {
                            if let Ty::Result(ok, _) = &vt {
                                self.insert_binding(name, (**ok).clone(), false, arm.span)?;
                            } else {
                                return Err(self.err(
                                    arm.span,
                                    "E2006",
                                    format!("match pattern 'ok' requires Result, found '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::Err(name) => {
                            if let Ty::Result(_, er) = &vt {
                                self.insert_binding(name, (**er).clone(), false, arm.span)?;
                            } else {
                                return Err(self.err(
                                    arm.span,
                                    "E2006",
                                    format!("match pattern 'err' requires Result, found '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::DotEnum(variant) => {
                            if let Ty::Named(ename) = &vt {
                                if let Some(variants) = self.enums.get(ename) {
                                    if !variants.contains(variant) {
                                        return Err(self.err(
                                            arm.span,
                                            "E2001",
                                            format!("enum '{}' has no variant '{}'", ename, variant),
                                        ));
                                    }
                                }
                            }
                        }
                        MatchPat::QualEnum { enum_name, variant } => {
                            let exp_e = Ty::Named(enum_name.clone());
                            if vt != exp_e {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("expected '{}', found '{}'", vt.display(), exp_e.display()),
                                ));
                            }
                            if let Some(variants) = self.enums.get(enum_name) {
                                if !variants.contains(variant) {
                                    return Err(self.err(
                                        arm.span,
                                        "E2001",
                                        format!("enum '{}' has no variant '{}'", enum_name, variant),
                                    ));
                                }
                            }
                        }
                        MatchPat::EnumPayload {
                            enum_name,
                            variant,
                            binding,
                        } => {
                            let ename = if let Some(en) = enum_name {
                                let exp_e = Ty::Named(en.clone());
                                if vt != exp_e {
                                    return Err(self.err(
                                        arm.span,
                                        "E2001",
                                        format!("expected '{}', found '{}'", vt.display(), exp_e.display()),
                                    ));
                                }
                                en.clone()
                            } else if let Ty::Named(en) = &vt {
                                en.clone()
                            } else {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("match pattern '.{}' requires enum, found '{}'", variant, vt.display()),
                                ));
                            };
                            let Some(pty) = self.enum_payloads.get(&(ename.clone(), variant.clone())).cloned() else {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("enum '{}' variant '{}' has no payload", ename, variant),
                                ));
                            };
                            if binding != "_" {
                                self.insert_binding(binding, pty, false, arm.span)?;
                            }
                        }
                        MatchPat::Int(v) => {
                            if !vt.is_int() || !vt.fits_int_literal(*v) {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("integer pattern '{}' does not match '{}'", v, vt.display()),
                                ));
                            }
                        }
                        MatchPat::Bool(_) => {
                            if vt != Ty::Bool {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("bool pattern does not match '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::Char(_) => {
                            if vt != Ty::Char {
                                return Err(self.err(
                                    arm.span,
                                    "E2001",
                                    format!("char pattern does not match '{}'", vt.display()),
                                ));
                            }
                        }
                        MatchPat::Or(pats) => {
                            self.check_or_pat(pats, &vt, arm.span)?;
                        }
                    }
                    if let Some(g) = &arm.guard {
                        let gt = self.check_expr(g, Some(&Ty::Bool))?;
                        if gt != Ty::Bool {
                            return Err(self.err(
                                g.span,
                                "E2002",
                                format!("match guard must be 'bool', found '{}'", gt.display()),
                            ));
                        }
                    }
                    let at = self.check_expr(&arm.value, result_ty.as_ref())?.resolve_default();
                    if let Some(ref rt) = result_ty {
                        self.expect_assignable(rt, &at, arm.value.span)?;
                    } else {
                        result_ty = Some(at);
                    }
                    self.scopes.pop();
                }
                Ok(result_ty.unwrap_or(Ty::Void))
            }
            ExprKind::OrElse { lhs, rhs } => {
                let lt = self.check_expr(lhs, None)?.resolve_default();
                let inner = match lt {
                    Ty::Optional(t) => *t,
                    Ty::Result(ok, _) => *ok,
                    other => {
                        return Err(self.err(
                            expr.span,
                            "E2004",
                            format!(
                                "orelse requires an optional or Result value, found '{}'",
                                other.display()
                            ),
                        ));
                    }
                };
                let rt = self.check_expr(rhs, Some(&inner))?;
                self.expect_assignable(&inner, &rt, rhs.span)?;
                Ok(inner)
            }
            ExprKind::Cast { expr: inner, ty } => {
                let src_ty = self.check_expr(inner, None)?;
                let dst_ty = self.resolve_type(ty)?;
                if !src_ty.is_castable() || !dst_ty.is_castable() {
                    return Err(self.err(
                        expr.span,
                        "E2008",
                        format!(
                            "cast from '{}' to '{}' is not allowed",
                            src_ty.display(),
                            dst_ty.display()
                        ),
                    ));
                }
                if let Ty::IntLit(v) = src_ty {
                    if dst_ty.is_int() && !dst_ty.fits_int_literal(v) {
                        return Err(self.err(
                            expr.span,
                            "E2010",
                            format!("literal '{}' not representable in '{}'", v, dst_ty.display()),
                        ));
                    }
                }
                Ok(dst_ty)
            }
            ExprKind::Call { callee, args, arg_names } => {
                if arg_names.iter().any(|n| n.is_some()) {
                    let pnames: Option<Vec<String>> = match &callee.kind {
                        ExprKind::Ident(name) => self.fn_param_names.get(name).cloned(),
                        ExprKind::Field { base, field } => {
                            if let Ok(Ty::Named(sn)) = self.check_expr(base, None) {
                                self.method_param_names.get(&(sn, field.clone())).cloned()
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some(names) = pnames {
                        let mut seen = HashSet::new();
                        for (i, label) in arg_names.iter().enumerate() {
                            if let Some(lbl) = label {
                                if !seen.insert(lbl.clone()) {
                                    return Err(self.err(
                                        args[i].span,
                                        "E2001",
                                        format!("duplicate named argument '{}'", lbl),
                                    ));
                                }
                                if !names.iter().any(|n| n == lbl) {
                                    return Err(self.err(
                                        args[i].span,
                                        "E2001",
                                        format!("unknown argument label '{}'", lbl),
                                    ));
                                }
                            } else if let Some(pn) = names.get(i) {
                                seen.insert(pn.clone());
                            }
                        }
                    }
                }
                if let ExprKind::Ident(name) = &callee.kind {
                    if let Some(binding) = self.lookup(name) {
                        if let Ty::Fn(param_tys, ret_ty) = binding.ty.clone() {
                            if args.len() != param_tys.len() {
                                return Err(self.err(
                                    expr.span,
                                    "E2001",
                                    format!(
                                        "lambda '{}' expects {} arguments, found {}",
                                        name,
                                        param_tys.len(),
                                        args.len()
                                    ),
                                ));
                            }
                            for (a, pt) in args.iter().zip(param_tys.iter()) {
                                let at = self.check_expr(a, Some(pt))?.resolve_default();
                                self.expect_assignable(pt, &at, a.span)?;
                            }
                            return Ok(*ret_ty);
                        }
                    }
                }
                if let ExprKind::Ident(name) = &callee.kind {
                    if name == "assert" {
                        if args.len() != 1 {
                            return Err(self.err(
                                expr.span,
                                "E2001",
                                "assert expects exactly 1 bool argument",
                            ));
                        }
                        let ct = self.check_expr(&args[0], Some(&Ty::Bool))?.resolve_default();
                        if ct != Ty::Bool {
                            return Err(self.err(
                                args[0].span,
                                "E2002",
                                format!("assert condition must be 'bool', found '{}'", ct.display()),
                            ));
                        }
                        return Ok(Ty::Void);
                    }
                    if name == "print" || name == "println" {
                        if args.len() > 1 {
                            return Err(self.err(
                                expr.span,
                                "E2001",
                                format!("{} expects 0 or 1 string argument", name),
                            ));
                        }
                        if let Some(a) = args.first() {
                            match &a.kind {
                                ExprKind::Str(_) | ExprKind::FStr(_) => {
                                    self.check_expr(a, None)?;
                                }
                                _ => {
                                    let t = self.check_expr(a, None)?.resolve_default();
                                    if t != Ty::Str && !matches!(&t, Ty::Named(n) if n == "String") {
                                        return Err(self.err(
                                            a.span,
                                            "E2001",
                                            format!("{} expects 'str' or 'String', found '{}'", name, t.display()),
                                        ));
                                    }
                                }
                            }
                        }
                        return Ok(Ty::Void);
                    }
                    if let Some(sig) = self.fns.get(name).cloned() {
                        let mut subst: HashMap<String, Ty> = HashMap::new();
                        for (i, a) in args.iter().enumerate() {
                            if let Some(Ty::TypeParam(tp)) = sig.params.get(i) {
                                let at = self.check_expr(a, None)?.resolve_default();
                                subst.entry(tp.clone()).or_insert(at);
                            } else {
                                self.check_expr(a, sig.params.get(i))?;
                            }
                        }
                        if let Ty::TypeParam(tp) = &sig.ret {
                            if let Some(concrete) = subst.get(tp) {
                                return Ok(concrete.clone());
                            }
                        }
                        for wb in &sig.where_bounds {
                            if wb.bound == "Copy" {
                                continue;
                            }
                            if let Some(Ty::Named(sname)) = subst.get(&wb.param) {
                                if !self.trait_impls.contains(&(sname.clone(), wb.bound.clone())) {
                                    return Err(self.err(
                                        expr.span,
                                        "E2001",
                                        format!(
                                            "type '{}' does not implement trait '{}'",
                                            sname, wb.bound
                                        ),
                                    ));
                                }
                            }
                        }
                        return Ok(sig.ret);
                    }
                    return Err(self.err(
                        callee.span,
                        "E3003",
                        format!("undeclared identifier '{}'", name),
                    ));
                }
                for a in args {
                    self.check_expr(a, None)?;
                }
                if let ExprKind::Field { base, field } = &callee.kind {
                    if let ExprKind::Ident(mod_name) = &base.kind {
                        if let Some(exports) = self.imported_mods.get(mod_name).cloned() {
                            match exports.get(field) {
                                Some(Item::Fn(f)) => {
                                    let mut params = Vec::new();
                                    for p in &f.params {
                                        if let Some(tr) = &p.ty {
                                            params.push(self.resolve_type(tr).unwrap_or(Ty::Void));
                                        }
                                    }
                                    let ret = f
                                        .ret_ty
                                        .as_ref()
                                        .and_then(|r| self.resolve_type(r).ok())
                                        .unwrap_or(Ty::Void);
                                    for (i, a) in args.iter().enumerate() {
                                        self.check_expr(a, params.get(i))?;
                                    }
                                    return Ok(ret);
                                }
                                _ => {
                                    return Err(self.err(
                                        expr.span,
                                        "E3003",
                                        format!(
                                            "public function '{}' not found in module '{}'",
                                            field, mod_name
                                        ),
                                    ));
                                }
                            }
                        }
                    }
                    if matches!(&base.kind, ExprKind::Ident(n) if n == "Vec") && field == "new" {
                        if let Some(exp @ Ty::Generic(gn, _)) = expected {
                            if gn == "Vec" {
                                return Ok(exp.clone());
                            }
                        }
                        return Err(self.err(
                            expr.span,
                            "E2001",
                            "Vec.new() requires an explicit type annotation (e.g. var v: Vec<i32> = Vec.new();)",
                        ));
                    }
                    if matches!(&base.kind, ExprKind::Ident(n) if n == "Box") && field == "new" {
                        if args.len() != 1 {
                            return Err(self.err(
                                expr.span,
                                "E2001",
                                "Box.new() expects 1 argument",
                            ));
                        }
                        let elem_exp = match expected {
                            Some(Ty::Generic(gn, gargs)) if gn == "Box" => gargs.first(),
                            _ => None,
                        };
                        let at = self.check_expr(&args[0], elem_exp)?.resolve_default();
                        return Ok(Ty::Generic("Box".into(), vec![at]));
                    }
                    if matches!(&base.kind, ExprKind::Ident(n) if n == "HashMap") && field == "new" {
                        if let Some(exp @ Ty::Generic(gn, _)) = expected {
                            if gn == "HashMap" {
                                return Ok(exp.clone());
                            }
                        }
                        return Err(self.err(
                            expr.span,
                            "E2001",
                            "HashMap.new() requires an explicit type annotation (e.g. var m: HashMap<str, i32> = HashMap.new();)",
                        ));
                    }
                    if let ExprKind::Ident(ename) = &base.kind {
                        if let Some(pty) = self.enum_payloads.get(&(ename.clone(), field.clone())).cloned() {
                            if args.len() != 1 {
                                return Err(self.err(
                                    expr.span,
                                    "E2001",
                                    format!("enum variant '{}.{}' expects 1 payload argument", ename, field),
                                ));
                            }
                            let at = self.check_expr(&args[0], Some(&pty))?.resolve_default();
                            self.expect_assignable(&pty, &at, args[0].span)?;
                            return Ok(Ty::Named(ename.clone()));
                        }
                    }
                    let bt = self.check_expr(base, None)?;
                    if bt == Ty::Str && field == "len" {
                        return Ok(Ty::Usize);
                    }
                    if let Ty::Array(elem, _) = &bt {
                        if field == "as_span" {
                            return Ok(Ty::Generic("Span".into(), vec![(**elem).clone()]));
                        }
                        if field == "len" {
                            return Ok(Ty::Usize);
                        }
                    }
                    if let Ty::Generic(gn, gargs) = &bt {
                        if gn == "Vec" {
                            let elem = gargs.first().cloned().unwrap_or(Ty::Void);
                            return match field.as_str() {
                                "len" | "cap" => Ok(Ty::Usize),
                                "is_empty" => Ok(Ty::Bool),
                                "as_span" => Ok(Ty::Generic("Span".into(), vec![elem])),
                                "pop" => Ok(Ty::Optional(Box::new(elem))),
                                "try_push" => Ok(Ty::Result(
                                    Box::new(Ty::Bool),
                                    Box::new(Ty::Named("AllocErr".into())),
                                )),
                                _ => Ok(Ty::Void),
                            };
                        }
                        if gn == "Box" {
                            let elem = gargs.first().cloned().unwrap_or(Ty::Void);
                            return match field.as_str() {
                                "get" => Ok(elem),
                                _ => Ok(Ty::Void),
                            };
                        }
                        if gn == "HashMap" {
                            let val_ty = gargs.get(1).cloned().unwrap_or(Ty::Void);
                            if field == "set" || field == "get" || field == "contains" || field == "remove" {
                                if let Some(k_ty) = gargs.first() {
                                    if let Some(a0) = args.first() {
                                        let kt = self.check_expr(a0, Some(k_ty))?;
                                        self.expect_assignable(k_ty, &kt, a0.span)?;
                                    }
                                }
                                if field == "set" {
                                    if let Some(a1) = args.get(1) {
                                        let vt = self.check_expr(a1, Some(&val_ty))?;
                                        self.expect_assignable(&val_ty, &vt, a1.span)?;
                                    }
                                }
                            }
                            return match field.as_str() {
                                "len" | "cap" => Ok(Ty::Usize),
                                "is_empty" | "contains" | "remove" => Ok(Ty::Bool),
                                "get" => Ok(Ty::Optional(Box::new(val_ty))),
                                _ => Ok(Ty::Void),
                            };
                        }
                        if gn == "Span" {
                            let elem = gargs.first().cloned().unwrap_or(Ty::Void);
                            return match field.as_str() {
                                "len" => Ok(Ty::Usize),
                                "is_empty" => Ok(Ty::Bool),
                                "slice" => Ok(Ty::Generic("Span".into(), vec![elem])),
                                _ => Ok(Ty::Void),
                            };
                        }
                    }
                    if let Ty::TypeParam(tp) = &bt {
                        for wb in &self.current_bounds {
                            if &wb.param == tp {
                                if let Some(reqs) = self.traits.get(&wb.bound) {
                                    if let Some((_, msig)) = reqs.iter().find(|(n, _)| n == field) {
                                        return Ok(msig.ret.clone());
                                    }
                                }
                            }
                        }
                    }
                    if let Ty::Named(sname) = bt {
                        if let Some(mret) = self.find_method_ret(&sname, field) {
                            return Ok(mret);
                        }
                    }
                }
                Ok(Ty::Void)
            }
            ExprKind::SuperCall { method, args } => {
                for a in args {
                    self.check_expr(a, None)?;
                }
                let Some(cur_struct) = &self.current_struct else {
                    return Err(self.err(
                        expr.span,
                        "E4003",
                        "super call is only allowed inside an impl method",
                    ));
                };
                let parent = self
                    .structs
                    .get(cur_struct)
                    .and_then(|s| s.super_name.clone());
                let Some(parent_name) = parent else {
                    return Err(self.err(
                        expr.span,
                        "E4003",
                        format!("struct '{}' has no parent for super.{}()", cur_struct, method),
                    ));
                };
                if let Some(sig) = self
                    .structs
                    .get(&parent_name)
                    .and_then(|s| s.methods.get(method))
                {
                    return Ok(sig.ret.clone());
                }
                Err(self.err(
                    expr.span,
                    "E4003",
                    format!("super method '{}' not found in '{}'", method, parent_name),
                ))
            }
            ExprKind::Field { base, field } => {
                if let ExprKind::Ident(mod_name) = &base.kind {
                    if let Some(exports) = self.imported_mods.get(mod_name).cloned() {
                        return match exports.get(field) {
                            Some(Item::Const(c)) => self.resolve_type(&c.ty),
                            Some(Item::Enum(e)) => Ok(Ty::Named(e.name.clone())),
                            Some(Item::Struct(s)) => Ok(Ty::Named(s.name.clone())),
                            _ => Err(self.err(
                                expr.span,
                                "E3003",
                                format!(
                                    "public item '{}' not found in module '{}'",
                                    field, mod_name
                                ),
                            )),
                        };
                    }
                }
                let bt = self.check_expr(base, None)?;
                if let Ty::Named(sname) = bt {
                    if self.enums.contains_key(&sname) {
                        return Ok(Ty::Named(sname));
                    }
                    if let Some(fty) = self.find_field_ty(&sname, field) {
                        return Ok(fty);
                    }
                }
                Ok(Ty::I32)
            }
            ExprKind::Index { base, index } => {
                let bt = self.check_expr(base, None)?;
                self.check_expr(index, Some(&Ty::I32))?;
                match bt {
                    Ty::Array(elem, _) => Ok(*elem),
                    Ty::Str => Ok(Ty::U8),
                    Ty::Generic(gn, args) if gn == "Vec" || gn == "Span" => {
                        Ok(args.into_iter().next().unwrap_or(Ty::Void))
                    }
                    other => Ok(other),
                }
            }
            ExprKind::ObjLit { name, fields, .. } => {
                if !self.structs.contains_key(name) {
                    return Err(self.err(
                        expr.span,
                        "E2012",
                        format!("unknown type '{}'", name),
                    ));
                }
                for f in fields {
                    let fexp = self.find_field_ty(name, &f.name);
                    let ft = self.check_expr(&f.value, fexp.as_ref())?;
                    if let Some(exp) = fexp {
                        self.expect_assignable(&exp, &ft, f.value.span)?;
                    }
                }
                Ok(Ty::Named(name.clone()))
            }
            ExprKind::ArrayLit(elems) => {
                let elem_exp = match expected {
                    Some(Ty::Array(e, _)) => Some(e.as_ref()),
                    _ => None,
                };
                let mut ety = Ty::I32;
                for (i, e) in elems.iter().enumerate() {
                    let t = self.check_expr(e, elem_exp)?.resolve_default();
                    if i == 0 {
                        ety = t;
                    }
                }
                Ok(Ty::Array(Box::new(ety), elems.len() as u64))
            }
            ExprKind::Tuple(elems) => {
                let exp_elems = match expected {
                    Some(Ty::Tuple(es)) => Some(es),
                    _ => None,
                };
                let mut tys = Vec::new();
                for (i, e) in elems.iter().enumerate() {
                    let exp = exp_elems.and_then(|es| es.get(i));
                    tys.push(self.check_expr(e, exp)?.resolve_default());
                }
                Ok(Ty::Tuple(tys))
            }
            ExprKind::Lambda {
                params,
                ret_ty,
                expr_body,
                block_body,
            } => {
                let mut param_tys = Vec::new();
                let saved_ret = self.current_ret.clone();
                let exp_ret = match ret_ty {
                    Some(r) => self.resolve_type(r)?,
                    None => Ty::Void,
                };
                self.current_ret = exp_ret.clone();
                self.scopes.push(HashMap::new());
                for p in params {
                    let pt = match &p.ty {
                        Some(tr) => self.resolve_type(tr)?,
                        None => Ty::I32,
                    };
                    self.insert_binding(&p.name, pt.clone(), p.kind == ParamKind::Mut, p.span)?;
                    param_tys.push(pt);
                }
                let final_ret = if let Some(eb) = expr_body {
                    let bt = self.check_expr(eb, ret_ty.as_ref().map(|_| &exp_ret))?.resolve_default();
                    if ret_ty.is_some() {
                        self.expect_assignable(&exp_ret, &bt, eb.span)?;
                        exp_ret
                    } else {
                        bt
                    }
                } else if let Some(bb) = block_body {
                    let _ = self.check_stmts_with_unreachable(&bb.stmts)?;
                    exp_ret
                } else {
                    exp_ret
                };
                self.scopes.pop();
                self.current_ret = saved_ret;
                Ok(Ty::Fn(param_tys, Box::new(final_ret)))
            }
            ExprKind::RawExpr(raw) => match &raw.ret_ty {
                Some(r) => self.resolve_type(r),
                None => Ok(Ty::Void),
            },
        }
    }

    fn find_field_ty(&self, struct_name: &str, field: &str) -> Option<Ty> {
        let mut cur = Some(struct_name.to_string());
        while let Some(name) = cur {
            let info = self.structs.get(&name)?;
            if let Some(ty) = info.fields.get(field) {
                return Some(ty.clone());
            }
            cur = info.super_name.clone();
        }
        None
    }

    fn find_method_ret(&self, struct_name: &str, method: &str) -> Option<Ty> {
        let mut cur = Some(struct_name.to_string());
        while let Some(name) = cur {
            let info = self.structs.get(&name)?;
            if let Some(sig) = info.methods.get(method) {
                return Some(sig.ret.clone());
            }
            cur = info.super_name.clone();
        }
        None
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
        TypeChecker::new(path).check_program(&prog)
    }

    #[test]
    fn stage3_fail_fixtures_match_expected_codes() {
        let cases = [
            ("../examples/fail/fail_let_reassign.cib", "E3002"),
            ("../examples/fail/fail_literal_overflow.cib", "E2010"),
            ("../examples/fail/fail_range_type.cib", "E2011"),
            ("../examples/fail/fail_implicit_conv.cib", "E2001"),
            ("../examples/fail/fail_cast_struct.cib", "E2008"),
            ("../examples/fail/fail_unknown_type.cib", "E2012"),
            ("../examples/fail/fail_dup_def.cib", "E1005"),
            ("../examples/fail/fail_main_omit.cib", "E1004"),
            ("../examples/fail/fail_method_field_conflict.cib", "E4004"),
            ("../examples/fail/fail_super_missing.cib", "E4003"),
            ("../examples/fail/fail_cyclic.cib", "E4001"),
            ("../examples/fail/fail_nonbool_cond.cib", "E2002"),
            ("../examples/fail/fail_shadow.cib", "E3001"),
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
    fn stage3_pass_fixtures_typecheck() {
        for path in [
            "../examples/pass/pass_basic.cib",
            "../examples/pass/pass_literals.cib",
            "../examples/pass/pass_struct.cib",
            "../examples/pass/pass_loop.cib",
            "../examples/pass/pass_i8.cib",
            "../examples/pass/pass_impl.cib",
            "../examples/pass/pass_borrow.cib",
        ] {
            check_file(path).unwrap_or_else(|d| panic!("{} failed: {}", path, d));
        }
    }
}
