use crate::ast::*;
use crate::diag::Diagnostic;
use crate::lexer::{Spanned, Token};

#[allow(dead_code)]
pub struct Parser<'a> {
    file: &'a str,
    src: &'a str,
    tokens: Vec<Spanned>,
    pos: usize,
    next_expr_id: u32,
}

#[allow(dead_code)]
impl<'a> Parser<'a> {
    pub fn new(file: &'a str, src: &'a str, tokens: Vec<Spanned>) -> Self {
        Self {
            file,
            src,
            tokens,
            pos: 0,
            next_expr_id: 1,
        }
    }

    fn next_id(&mut self) -> u32 {
        let id = self.next_expr_id;
        self.next_expr_id = self.next_expr_id.wrapping_add(1).max(1);
        id
    }

    fn cur(&self) -> &Spanned {
        self.tokens
            .get(self.pos)
            .unwrap_or_else(|| self.tokens.last().expect("EOF token required"))
    }

    fn peek(&self, offset: usize) -> &Spanned {
        self.tokens
            .get(self.pos + offset)
            .unwrap_or_else(|| self.tokens.last().expect("EOF token required"))
    }

    fn span(&self) -> Span {
        let s = self.cur();
        Span::new(s.line, s.col)
    }

    fn err(&self, span: Span, msg: impl Into<String>) -> Diagnostic {
        Diagnostic::new(self.file, span.line, span.col, "E1002", msg)
    }

    fn err_here(&self, msg: impl Into<String>) -> Diagnostic {
        self.err(self.span(), msg)
    }

    fn bump(&mut self) -> Spanned {
        let s = self.cur().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        s
    }

    fn eat(&mut self, tok: &Token) -> bool {
        if &self.cur().token == tok {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, tok: &Token, label: &str) -> Result<Spanned, Diagnostic> {
        if &self.cur().token == tok {
            Ok(self.bump())
        } else {
            Err(self.err_here(format!("expected {}, found {:?}", label, self.cur().token)))
        }
    }

    fn expect_ident(&mut self, label: &str) -> Result<(String, Span), Diagnostic> {
        match &self.cur().token {
            Token::Ident(name) => {
                let name = name.clone();
                let sp = self.span();
                self.bump();
                Ok((name, sp))
            }
            other => Err(self.err_here(format!("expected {}, found {:?}", label, other))),
        }
    }

    pub fn parse_program(&mut self) -> Result<Program, Diagnostic> {
        let mut items = Vec::new();
        while self.cur().token != Token::Eof {
            if self.cur().token == Token::Import {
                items.extend(self.parse_import_items()?);
            } else {
                items.push(self.parse_item()?);
            }
        }
        Ok(Program { items })
    }

    fn parse_import_items(&mut self) -> Result<Vec<Item>, Diagnostic> {
        let sp = self.span();
        self.bump(); // import
        let (mut name, _) = self.expect_ident("module name")?;
        while self.eat(&Token::Dot) {
            if self.eat(&Token::LBrace) {
                let mut out = Vec::new();
                while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
                    let (sub, _) = self.expect_ident("submodule name")?;
                    out.push(Item::Import {
                        name: format!("{}/{}", name, sub),
                        alias: None,
                        items: Vec::new(),
                        span: sp,
                    });
                    if !self.eat(&Token::Comma) {
                        break;
                    }
                }
                self.expect(&Token::RBrace, "'}'")?;
                self.expect(&Token::Semi, "';'")?;
                return Ok(out);
            }
            let (seg, _) = self.expect_ident("module path segment")?;
            name.push('/');
            name.push_str(&seg);
        }
        let (alias, items) = if self.eat(&Token::As) {
            let (a, _) = self.expect_ident("module alias")?;
            (Some(a), Vec::new())
        } else if self.eat(&Token::LBrace) {
            let mut list = Vec::new();
            while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
                if self.eat(&Token::Star) {
                    list.push("*".to_string());
                } else {
                    let (sym, _) = self.expect_ident("imported symbol")?;
                    if self.eat(&Token::As) {
                        let (sym_alias, _) = self.expect_ident("symbol alias")?;
                        list.push(format!("{}:{}", sym, sym_alias));
                    } else {
                        list.push(sym);
                    }
                }
                if !self.eat(&Token::Comma) {
                    break;
                }
            }
            self.expect(&Token::RBrace, "'}'")?;
            (None, list)
        } else {
            (None, Vec::new())
        };
        self.expect(&Token::Semi, "';'")?;
        Ok(vec![Item::Import {
            name,
            alias,
            items,
            span: sp,
        }])
    }

    fn parse_item(&mut self) -> Result<Item, Diagnostic> {
        match &self.cur().token {
            Token::Import => {
                let sp = self.span();
                self.bump();
                let (mut name, _) = self.expect_ident("module name")?;
                while self.eat(&Token::Dot) {
                    let (seg, _) = self.expect_ident("module path segment")?;
                    name.push('/');
                    name.push_str(&seg);
                }
                let (alias, items) = if self.eat(&Token::As) {
                    let (a, _) = self.expect_ident("module alias")?;
                    (Some(a), Vec::new())
                } else if self.eat(&Token::LBrace) {
                    let mut list = Vec::new();
                    while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
                        if self.eat(&Token::Star) {
                            list.push("*".to_string());
                        } else {
                            let (sym, _) = self.expect_ident("imported symbol")?;
                            if self.eat(&Token::As) {
                                let (sym_alias, _) = self.expect_ident("symbol alias")?;
                                list.push(format!("{}:{}", sym, sym_alias));
                            } else {
                                list.push(sym);
                            }
                        }
                        if !self.eat(&Token::Comma) {
                            break;
                        }
                    }
                    self.expect(&Token::RBrace, "'}'")?;
                    (None, list)
                } else {
                    (None, Vec::new())
                };
                self.expect(&Token::Semi, "';'")?;
                Ok(Item::Import {
                    name,
                    alias,
                    items,
                    span: sp,
                })
            }
            Token::Pub => {
                self.bump();
                let mut item = self.parse_item()?;
                match &mut item {
                    Item::Const(c) => c.is_pub = true,
                    Item::Enum(e) => e.is_pub = true,
                    Item::Struct(s) => s.is_pub = true,
                    Item::Trait(t) => t.is_pub = true,
                    Item::Fn(f) => f.is_pub = true,
                    _ => return Err(self.err_here("'pub' is only allowed on const/enum/struct/trait/fn")),
                }
                Ok(item)
            }
            Token::Const => Ok(Item::Const(self.parse_const()?)),
            Token::Enum => Ok(Item::Enum(self.parse_enum()?)),
            Token::Trait => Ok(Item::Trait(self.parse_trait()?)),
            Token::Impl => Ok(Item::Impl(self.parse_impl()?)),
            Token::Inline | Token::Fn => Ok(Item::Fn(self.parse_fn()?)),
            Token::Ident(s) if s == "test" => {
                let sp = self.span();
                self.bump();
                let name = match self.cur().token.clone() {
                    Token::Str(t) => {
                        self.bump();
                        t
                    }
                    _ => "unnamed".to_string(),
                };
                let body = self.parse_block()?;
                Ok(Item::Test {
                    name,
                    body,
                    span: sp,
                })
            }
            Token::At => {
                let sp = self.span();
                self.bump();
                let (attr, _) = self.expect_ident("attribute name")?;
                match attr.as_str() {
                    "copy" => Ok(Item::Struct(self.parse_struct(true, sp)?)),
                    "raw" => {
                        let raw = self.parse_raw_block(sp, false)?;
                        Ok(Item::Raw(raw))
                    }
                    "link" => {
                        self.expect(&Token::LParen, "'('")?;
                        let lib = match self.cur().token.clone() {
                            Token::Str(s) => {
                                self.bump();
                                s
                            }
                            ref other => {
                                return Err(self.err_here(format!(
                                    "expected library name string in @link(...), found {:?}",
                                    other
                                )))
                            }
                        };
                        self.expect(&Token::RParen, "')'")?;
                        self.eat(&Token::Semi);
                        Ok(Item::Link { lib, span: sp })
                    }
                    "header" => {
                        self.expect(&Token::LParen, "'('")?;
                        let path = match self.cur().token.clone() {
                            Token::Str(s) => {
                                self.bump();
                                s
                            }
                            ref other => {
                                return Err(self.err_here(format!(
                                    "expected header path string in @header(...), found {:?}",
                                    other
                                )))
                            }
                        };
                        self.expect(&Token::RParen, "')'")?;
                        self.eat(&Token::Semi);
                        Ok(Item::Header { path, span: sp })
                    }
                    "cfg" => {
                        self.expect(&Token::LParen, "'('")?;
                        let (cond, _) = self.expect_ident("cfg condition")?;
                        self.expect(&Token::RParen, "')'")?;
                        let item = self.parse_item()?;
                        Ok(Item::Cfg {
                            cond,
                            item: Box::new(item),
                            span: sp,
                        })
                    }
                    "realtime" => {
                        let mut item = self.parse_item()?;
                        match &mut item {
                            Item::Fn(f) => f.is_realtime = true,
                            Item::ExternFn(ef) => ef.is_realtime = true,
                            Item::Cfg { item: inner, .. } => {
                                if let Item::Fn(f) = inner.as_mut() {
                                    f.is_realtime = true;
                                } else if let Item::ExternFn(ef) = inner.as_mut() {
                                    ef.is_realtime = true;
                                } else {
                                    return Err(self.err(sp, "@realtime can only be applied to functions"));
                                }
                            }
                            _ => return Err(self.err(sp, "@realtime can only be applied to functions")),
                        }
                        Ok(item)
                    }
                    other => Err(self.err(sp, format!("unknown attribute '@{}'", other))),
                }
            }
            Token::Extern => {
                let sp = self.span();
                self.bump();
                if matches!(&self.cur().token, Token::Ident(k) if k == "type") {
                    self.bump();
                    let (name, _) = self.expect_ident("extern type name")?;
                    self.expect(&Token::Semi, "';'")?;
                    return Ok(Item::ExternType { name, span: sp });
                }
                if self.cur().token == Token::Struct {
                    let s = self.parse_struct(true, sp)?;
                    return Ok(Item::ExternStruct {
                        name: s.name,
                        fields: s.fields,
                        span: sp,
                    });
                }
                self.expect(&Token::Fn, "'fn'")?;
                let (name, _) = self.expect_ident("extern function name")?;
                self.expect(&Token::LParen, "'('")?;
                let mut params = Vec::new();
                if self.cur().token != Token::RParen {
                    loop {
                        params.push(self.parse_param()?);
                        if !self.eat(&Token::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&Token::RParen, "')'")?;
                let ret_ty = if self.eat(&Token::Arrow) {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                self.expect(&Token::Semi, "';'")?;
                Ok(Item::ExternFn(ExternFnDecl {
                    is_realtime: false,
                    name,
                    params,
                    ret_ty,
                    span: sp,
                }))
            }
            Token::Struct => {
                let sp = self.span();
                Ok(Item::Struct(self.parse_struct(false, sp)?))
            }
            other => Err(self.err_here(format!("unexpected top-level token {:?}", other))),
        }
    }

    fn parse_const(&mut self) -> Result<ConstDecl, Diagnostic> {
        let sp = self.span();
        self.expect(&Token::Const, "'const'")?;
        let (name, _) = self.expect_ident("constant name")?;
        self.expect(&Token::Colon, "':'")?;
        let ty = self.parse_type()?;
        self.expect(&Token::Eq, "'='")?;
        let value = self.parse_expr(true)?;
        self.expect(&Token::Semi, "';'")?;
        Ok(ConstDecl {
            is_pub: false,
            name,
            ty,
            value,
            span: sp,
        })
    }

    fn parse_enum(&mut self) -> Result<EnumDecl, Diagnostic> {
        let sp = self.span();
        self.expect(&Token::Enum, "'enum'")?;
        let (name, _) = self.expect_ident("enum name")?;
        self.expect(&Token::LBrace, "'{'")?;
        let mut variants = Vec::new();
        while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
            let (vname, vsp) = self.expect_ident("enum variant name")?;
            let payload = if self.eat(&Token::LParen) {
                let pty = self.parse_type()?;
                self.expect(&Token::RParen, "')'")?;
                Some(pty)
            } else {
                None
            };
            let value = if payload.is_none() && self.eat(&Token::Eq) {
                let neg = self.eat(&Token::Minus);
                match self.cur().token {
                    Token::Int(n) => {
                        self.bump();
                        let val = if neg { -n } else { n };
                        if !(i64::MIN as i128..=i64::MAX as i128).contains(&val) {
                            return Err(self.err_here("enum discriminant out of i64 range"));
                        }
                        Some(val as i64)
                    }
                    ref other => {
                        return Err(self.err_here(format!(
                            "expected integer enum discriminant, found {:?}",
                            other
                        )))
                    }
                }
            } else {
                None
            };
            variants.push(EnumVariant {
                name: vname,
                payload,
                value,
                span: vsp,
            });
            if !self.eat(&Token::Comma) && self.cur().token != Token::RBrace {
                return Err(self.err_here("expected ',' or '}' in enum declaration"));
            }
        }
        self.expect(&Token::RBrace, "'}'")?;
        Ok(EnumDecl {
            is_pub: false,
            name,
            variants,
            span: sp,
        })
    }

    fn parse_type_params(&mut self) -> Result<Vec<String>, Diagnostic> {
        if !self.eat(&Token::LBracket) {
            return Ok(Vec::new());
        }
        let mut params = Vec::new();
        while self.cur().token != Token::RBracket {
            let (p, _) = self.expect_ident("type parameter")?;
            params.push(p);
            if !self.eat(&Token::Comma) {
                break;
            }
        }
        self.expect(&Token::RBracket, "']'")?;
        Ok(params)
    }

    fn parse_type_args(&mut self) -> Result<Vec<TypeRef>, Diagnostic> {
        let mut args = Vec::new();
        while self.cur().token != Token::Gt
            && self.cur().token != Token::Shr
            && self.cur().token != Token::RBracket
            && self.cur().token != Token::Eof
        {
            args.push(self.parse_type()?);
            if !self.eat(&Token::Comma) {
                break;
            }
        }
        Ok(args)
    }

    fn parse_struct(&mut self, is_copy: bool, sp: Span) -> Result<StructDecl, Diagnostic> {
        self.expect(&Token::Struct, "'struct'")?;
        let (name, _) = self.expect_ident("struct name")?;
        let type_params = self.parse_type_params()?;
        let super_name = if self.eat(&Token::Colon) {
            let (sname, _) = self.expect_ident("parent struct name")?;
            if self.cur().token == Token::Comma {
                return Err(self.err_here("multiple inheritance is not allowed"));
            }
            Some(sname)
        } else {
            None
        };
        let where_bounds = self.parse_where_bounds()?;
        self.expect(&Token::LBrace, "'{'")?;
        let mut fields = Vec::new();
        let mut destroy = None;
        while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
            if self.cur().token == Token::Destroy {
                if destroy.is_some() {
                    return Err(self.err_here("duplicate 'destroy' block in struct"));
                }
                self.bump();
                destroy = Some(self.parse_block()?);
                continue;
            }
            let (fname, fsp) = self.expect_ident("field name")?;
            self.expect(&Token::Colon, "':'")?;
            let ty = self.parse_type()?;
            let default = if self.eat(&Token::Eq) {
                Some(self.parse_expr(true)?)
            } else {
                None
            };
            self.expect(&Token::Semi, "';'")?;
            fields.push(FieldDecl {
                name: fname,
                ty,
                default,
                span: fsp,
            });
        }
        self.expect(&Token::RBrace, "'}'")?;
        Ok(StructDecl {
            is_pub: false,
            is_copy,
            name,
            type_params,
            where_bounds,
            super_name,
            fields,
            destroy,
            span: sp,
        })
    }

    fn parse_trait(&mut self) -> Result<TraitDecl, Diagnostic> {
        let sp = self.span();
        self.expect(&Token::Trait, "'trait'")?;
        let (name, _) = self.expect_ident("trait name")?;
        self.expect(&Token::LBrace, "'{'")?;
        let mut methods = Vec::new();
        while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
            let msp = self.span();
            self.expect(&Token::Fn, "'fn'")?;
            let (mname, _) = self.expect_ident("trait method name")?;
            self.expect(&Token::LParen, "'('")?;
            let mut params = Vec::new();
            if self.cur().token != Token::RParen {
                loop {
                    params.push(self.parse_param()?);
                    if !self.eat(&Token::Comma) {
                        break;
                    }
                }
            }
            self.expect(&Token::RParen, "')'")?;
            let ret_ty = if self.eat(&Token::Arrow) {
                Some(self.parse_type()?)
            } else {
                None
            };
            self.expect(&Token::Semi, "';'")?;
            methods.push(TraitMethod {
                name: mname,
                params,
                ret_ty,
                span: msp,
            });
        }
        self.expect(&Token::RBrace, "'}'")?;
        Ok(TraitDecl {
            is_pub: false,
            name,
            methods,
            span: sp,
        })
    }

    fn parse_impl(&mut self) -> Result<ImplDecl, Diagnostic> {
        let sp = self.span();
        self.expect(&Token::Impl, "'impl'")?;
        let type_params = self.parse_type_params()?;
        let (first_name, _) = self.expect_ident("impl target struct or trait name")?;
        let (trait_name, target_name) = if self.eat(&Token::For) {
            let (tname, _) = self.expect_ident("impl target struct name")?;
            (Some(first_name), tname)
        } else {
            (None, first_name)
        };
        let target_args = if self.eat(&Token::LBracket) {
            let args = self.parse_type_args()?;
            self.expect(&Token::RBracket, "']'")?;
            args
        } else {
            Vec::new()
        };
        let where_bounds = self.parse_where_bounds()?;
        self.expect(&Token::LBrace, "'{'")?;
        let mut methods = Vec::new();
        while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
            let mut is_rt = false;
            if self.eat(&Token::At) {
                let (attr, asp) = self.expect_ident("attribute name")?;
                if attr == "realtime" {
                    is_rt = true;
                } else {
                    return Err(self.err(asp, format!("unknown method attribute '@{}'", attr)));
                }
            }
            let mut m = self.parse_fn()?;
            if is_rt {
                m.is_realtime = true;
            }
            methods.push(m);
        }
        self.expect(&Token::RBrace, "'}'")?;
        Ok(ImplDecl {
            type_params,
            where_bounds,
            trait_name,
            target_name,
            target_args,
            methods,
            span: sp,
        })
    }

    fn parse_fn(&mut self) -> Result<FnDecl, Diagnostic> {
        let sp = self.span();
        let is_inline = self.eat(&Token::Inline);
        self.expect(&Token::Fn, "'fn'")?;
        let (name, _) = self.expect_ident("function name")?;
        let type_params = self.parse_type_params()?;
        self.expect(&Token::LParen, "'('")?;
        let mut params = Vec::new();
        if self.cur().token != Token::RParen {
            loop {
                params.push(self.parse_param()?);
                if !self.eat(&Token::Comma) {
                    break;
                }
            }
        }
        self.expect(&Token::RParen, "')'")?;
        let ret_ty = if self.eat(&Token::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let where_bounds = self.parse_where_bounds()?;
        let body = self.parse_block()?;
        Ok(FnDecl {
            is_pub: false,
            is_inline,
            is_realtime: false,
            name,
            type_params,
            where_bounds,
            params,
            ret_ty,
            body,
            span: sp,
        })
    }

    fn parse_where_bounds(&mut self) -> Result<Vec<WhereBound>, Diagnostic> {
        let mut bounds = Vec::new();
        if matches!(&self.cur().token, Token::Ident(s) if s == "where") {
            self.bump();
            loop {
                let (param, psp) = self.expect_ident("type parameter name")?;
                self.expect(&Token::Colon, "':'")?;
                let (bound, _) = self.expect_ident("trait/constraint bound")?;
                bounds.push(WhereBound {
                    param,
                    bound,
                    span: psp,
                });
                if !self.eat(&Token::Comma) {
                    break;
                }
            }
        }
        Ok(bounds)
    }

    fn parse_param(&mut self) -> Result<Param, Diagnostic> {
        let sp = self.span();
        if self.eat(&Token::SelfKw) {
            return Ok(Param {
                kind: ParamKind::SelfRef,
                name: "self".into(),
                ty: None,
                default_val: None,
                span: sp,
            });
        }
        if self.cur().token == Token::Mut && self.peek(1).token == Token::SelfKw {
            self.bump();
            self.bump();
            return Ok(Param {
                kind: ParamKind::SelfMut,
                name: "self".into(),
                ty: None,
                default_val: None,
                span: sp,
            });
        }
        let kind = if self.eat(&Token::Brw) {
            ParamKind::Brw
        } else if self.eat(&Token::Mut) {
            ParamKind::Mut
        } else {
            ParamKind::Value
        };
        let (name, _) = self.expect_ident("parameter name")?;
        self.expect(&Token::Colon, "':'")?;
        let ty = self.parse_type()?;
        let default_val = if self.eat(&Token::Eq) {
            Some(self.parse_expr(true)?)
        } else {
            None
        };
        Ok(Param {
            kind,
            name,
            ty: Some(ty),
            default_val,
            span: sp,
        })
    }

    fn parse_type(&mut self) -> Result<TypeRef, Diagnostic> {
        let sp = self.span();
        let kind = if self.eat(&Token::LBracket) {
            let len = match self.cur().token {
                Token::Int(n) if n >= 0 => {
                    self.bump();
                    n as u64
                }
                ref other => {
                    return Err(self.err_here(format!(
                        "expected non-negative array length, found {:?}",
                        other
                    )))
                }
            };
            self.expect(&Token::RBracket, "']'")?;
            let elem = self.parse_type()?;
            TypeKind::Array {
                elem: Box::new(elem),
                len,
            }
        } else if self.eat(&Token::LParen) {
            let mut elems = Vec::new();
            elems.push(self.parse_type()?);
            while self.eat(&Token::Comma) {
                elems.push(self.parse_type()?);
            }
            self.expect(&Token::RParen, "')'")?;
            if elems.len() < 2 || elems.len() > 3 {
                return Err(self.err(sp, "tuple type supports 2 or 3 elements"));
            }
            TypeKind::Tuple(elems)
        } else {
            let name = self.parse_type_name()?;
            let args = if self.eat(&Token::Lt) {
                let a = self.parse_type_args()?;
                self.expect(&Token::Gt, "'>'")?;
                a
            } else if self.eat(&Token::LBracket) {
                let a = self.parse_type_args()?;
                self.expect(&Token::RBracket, "']'")?;
                a
            } else {
                Vec::new()
            };
            TypeKind::Named { name, args }
        };
        let optional = self.eat(&Token::Question);
        Ok(TypeRef {
            kind,
            optional,
            span: sp,
        })
    }

    fn parse_type_name(&mut self) -> Result<String, Diagnostic> {
        let tok = self.cur().token.clone();
        let name = match tok {
            Token::I8 => "i8",
            Token::I16 => "i16",
            Token::I32 => "i32",
            Token::I64 => "i64",
            Token::Isize => "isize",
            Token::U8 => "u8",
            Token::U16 => "u16",
            Token::U32 => "u32",
            Token::U64 => "u64",
            Token::Usize => "usize",
            Token::F32 => "f32",
            Token::F64 => "f64",
            Token::BoolTy => "bool",
            Token::CharTy => "char",
            Token::StrTy => "str",
            Token::RawPtr => "rawptr",
            Token::Ident(s) => {
                self.bump();
                return Ok(s);
            }
            other => return Err(self.err_here(format!("expected type name, found {:?}", other))),
        };
        self.bump();
        Ok(name.into())
    }

    fn parse_raw_block(&mut self, sp: Span, allow_ret: bool) -> Result<RawBlock, Diagnostic> {
        let mut captures = Vec::new();
        if self.eat(&Token::LParen) {
            if self.cur().token != Token::RParen {
                loop {
                    let csp = self.span();
                    let mode = match &self.cur().token {
                        Token::Ident(s) if s == "val" => {
                            self.bump();
                            RawCapMode::Val
                        }
                        Token::Mov => {
                            self.bump();
                            RawCapMode::Mov
                        }
                        Token::Mut => {
                            self.bump();
                            RawCapMode::Mut
                        }
                        Token::Brw => {
                            self.bump();
                            RawCapMode::Brw
                        }
                        Token::Ident(s) if s == "out" => {
                            self.bump();
                            RawCapMode::Out
                        }
                        ref other => {
                            return Err(self.err_here(format!(
                                "expected capture mode (val/mov/mut/brw/out), found {:?}",
                                other
                            )))
                        }
                    };
                    let (cname, _) = self.expect_ident("captured variable name")?;
                    captures.push(RawCap {
                        mode,
                        name: cname,
                        span: csp,
                    });
                    if !self.eat(&Token::Comma) {
                        break;
                    }
                }
            }
            self.expect(&Token::RParen, "')'")?;
        }
        let ret_ty = if allow_ret && self.eat(&Token::Arrow) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let body = match self.cur().token.clone() {
            Token::RawBody(b) => {
                self.bump();
                b
            }
            ref other => {
                return Err(self.err_here(format!("expected @raw body block, found {:?}", other)))
            }
        };
        Ok(RawBlock {
            captures,
            ret_ty,
            body,
            span: sp,
        })
    }

    fn parse_block(&mut self) -> Result<Block, Diagnostic> {
        let sp = self.span();
        self.expect(&Token::LBrace, "'{'")?;
        let mut stmts = Vec::new();
        while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
            stmts.push(self.parse_stmt()?);
        }
        self.expect(&Token::RBrace, "'}'")?;
        Ok(Block { stmts, span: sp })
    }

    fn parse_stmt(&mut self) -> Result<Stmt, Diagnostic> {
        let sp = self.span();
        match &self.cur().token {
            Token::Let | Token::Var => {
                let is_var = self.cur().token == Token::Var;
                self.bump();
                if self.eat(&Token::LParen) {
                    let mut names = Vec::new();
                    let (first, _) = self.expect_ident("tuple binding name")?;
                    names.push(first);
                    while self.eat(&Token::Comma) {
                        let (next, _) = self.expect_ident("tuple binding name")?;
                        names.push(next);
                    }
                    self.expect(&Token::RParen, "')'")?;
                    if !self.eat(&Token::Eq) {
                        return Err(self.err(sp, "tuple destructuring binding must be initialized"));
                    }
                    let init = self.parse_expr(true)?;
                    self.expect(&Token::Semi, "';'")?;
                    return Ok(Stmt::LetTuple {
                        is_var,
                        names,
                        init,
                        span: sp,
                    });
                }
                let (name, _) = self.expect_ident("binding name")?;
                let ty = if self.eat(&Token::Colon) {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                if !self.eat(&Token::Eq) {
                    return Err(self.err(sp, format!("binding '{}' must be initialized", name)));
                }
                let init = self.parse_binary(1, true, false)?;
                if self.eat(&Token::OrElse) {
                    if matches!(
                        self.cur().token,
                        Token::Return | Token::Break | Token::Continue
                    ) {
                        let dsp = self.span();
                        let diverge = match self.cur().token {
                            Token::Return => {
                                self.bump();
                                let value = if self.cur().token == Token::Semi {
                                    None
                                } else {
                                    Some(self.parse_expr(true)?)
                                };
                                Stmt::Return { value, span: dsp }
                            }
                            Token::Break => {
                                self.bump();
                                Stmt::Break(dsp)
                            }
                            Token::Continue => {
                                self.bump();
                                Stmt::Continue(dsp)
                            }
                            _ => unreachable!(),
                        };
                        self.expect(&Token::Semi, "';'")?;
                        return Ok(Stmt::LetOrElse {
                            is_var,
                            name,
                            ty,
                            value: init,
                            diverge: Box::new(diverge),
                            span: sp,
                        });
                    }
                    let rhs = self.parse_binary(0, true, false)?;
                    self.expect(&Token::Semi, "';'")?;
                    return Ok(Stmt::Let {
                        is_var,
                        name,
                        ty,
                        init: Expr {
                            id: self.next_id(),
                            kind: ExprKind::OrElse {
                                lhs: Box::new(init),
                                rhs: Box::new(rhs),
                            },
                            span: sp,
                        },
                        span: sp,
                    });
                } else if self.eat(&Token::Else) {
                    self.expect(&Token::Err, "'err'")?;
                    let (err_name, _) = self.expect_ident("error binding name")?;
                    let body = self.parse_block()?;
                    self.eat(&Token::Semi);
                    return Ok(Stmt::LetElseErr {
                        is_var,
                        name,
                        ty,
                        value: init,
                        err_name,
                        body,
                        span: sp,
                    });
                }
                self.expect(&Token::Semi, "';'")?;
                Ok(Stmt::Let {
                    is_var,
                    name,
                    ty,
                    init,
                    span: sp,
                })
            }
            Token::Brw | Token::Mut => {
                let is_mut = self.cur().token == Token::Mut;
                self.bump();
                let (name, _) = self.expect_ident("borrow binding name")?;
                self.expect(&Token::Eq, "'='")?;
                let init = self.parse_expr(true)?;
                self.expect(&Token::Semi, "';'")?;
                Ok(Stmt::Borrow {
                    is_mut,
                    name,
                    init,
                    span: sp,
                })
            }
            Token::Return => {
                self.bump();
                let value = if self.cur().token == Token::Semi {
                    None
                } else {
                    Some(self.parse_expr(true)?)
                };
                self.expect(&Token::Semi, "';'")?;
                Ok(Stmt::Return { value, span: sp })
            }
            Token::Break => {
                self.bump();
                self.expect(&Token::Semi, "';'")?;
                Ok(Stmt::Break(sp))
            }
            Token::Continue => {
                self.bump();
                self.expect(&Token::Semi, "';'")?;
                Ok(Stmt::Continue(sp))
            }
            Token::If => self.parse_if(),
            Token::Match => self.parse_match(),
            Token::LBrace => Ok(Stmt::Block(self.parse_block()?)),
            Token::While => {
                self.bump();
                let cond = self.parse_expr(false)?;
                let body = self.parse_block()?;
                Ok(Stmt::While {
                    cond,
                    body,
                    span: sp,
                })
            }
            Token::For => {
                self.bump();
                let (index_var, is_mut, var) = if self.eat(&Token::Mut) {
                    let (v, _) = self.expect_ident("loop variable")?;
                    (None, true, v)
                } else {
                    let (first, _) = self.expect_ident("loop variable")?;
                    if self.eat(&Token::Comma) {
                        let m = self.eat(&Token::Mut);
                        let (second, _) = self.expect_ident("loop element variable")?;
                        (Some(first), m, second)
                    } else {
                        (None, false, first)
                    }
                };
                self.expect(&Token::In, "'in'")?;
                let start = self.parse_expr(false)?;
                if self.eat(&Token::DotDotEq) {
                    if is_mut || index_var.is_some() {
                        return Err(self.err(sp, "range for-loop does not support 'mut' or index binding"));
                    }
                    let end = self.parse_expr(false)?;
                    let body = self.parse_block()?;
                    Ok(Stmt::For {
                        var,
                        start,
                        end,
                        inclusive: true,
                        body,
                        span: sp,
                    })
                } else if self.eat(&Token::DotDot) {
                    if is_mut || index_var.is_some() {
                        return Err(self.err(sp, "range for-loop does not support 'mut' or index binding"));
                    }
                    let end = self.parse_expr(false)?;
                    let body = self.parse_block()?;
                    Ok(Stmt::For {
                        var,
                        start,
                        end,
                        inclusive: false,
                        body,
                        span: sp,
                    })
                } else {
                    let body = self.parse_block()?;
                    Ok(Stmt::ForEach {
                        index_var,
                        is_mut,
                        var,
                        iter: start,
                        body,
                        span: sp,
                    })
                }
            }
            Token::Defer => {
                self.bump();
                let body = if self.cur().token == Token::LBrace {
                    let b = self.parse_block()?;
                    self.eat(&Token::Semi);
                    b
                } else {
                    let expr = self.parse_binary(0, true, true)?;
                    let stmt = if self.eat(&Token::Eq) {
                        let value = self.parse_expr(true)?;
                        self.expect(&Token::Semi, "';'")?;
                        Stmt::Assign {
                            target: expr,
                            value,
                            span: sp,
                        }
                    } else {
                        self.expect(&Token::Semi, "';'")?;
                        Stmt::Expr(expr)
                    };
                    Block {
                        stmts: vec![stmt],
                        span: sp,
                    }
                };
                Ok(Stmt::Defer { body, span: sp })
            }
            Token::At => {
                self.bump();
                let (attr, _) = self.expect_ident("attribute name")?;
                if attr != "raw" {
                    return Err(self.err(sp, format!("unexpected attribute '@{}'", attr)));
                }
                let raw = self.parse_raw_block(sp, false)?;
                Ok(Stmt::Raw(raw))
            }
            _ => {
                let expr = self.parse_binary(0, true, true)?;
                if self.eat(&Token::Eq) {
                    let value = self.parse_expr(true)?;
                    self.expect(&Token::Semi, "';'")?;
                    Ok(Stmt::Assign {
                        target: expr,
                        value,
                        span: sp,
                    })
                } else if let Some(bin_op) = match self.cur().token {
                    Token::PlusEq => Some(BinOp::Add),
                    Token::MinusEq => Some(BinOp::Sub),
                    Token::StarEq => Some(BinOp::Mul),
                    Token::SlashEq => Some(BinOp::Div),
                    Token::PercentEq => Some(BinOp::Mod),
                    Token::AndEq => Some(BinOp::BitAnd),
                    Token::OrEq => Some(BinOp::BitOr),
                    Token::CaretEq => Some(BinOp::BitXor),
                    Token::ShlEq => Some(BinOp::Shl),
                    Token::ShrEq => Some(BinOp::Shr),
                    _ => None,
                } {
                    self.bump();
                    let rhs = self.parse_expr(true)?;
                    self.expect(&Token::Semi, "';'")?;
                    Ok(Stmt::Assign {
                        target: expr.clone(),
                        value: Expr {
                            id: self.next_id(),
                            kind: ExprKind::Binary {
                                op: bin_op,
                                lhs: Box::new(expr),
                                rhs: Box::new(rhs),
                            },
                            span: sp,
                        },
                        span: sp,
                    })
                } else {
                    self.expect(&Token::Semi, "';'")?;
                    Ok(Stmt::Expr(expr))
                }
            }
        }
    }

    fn parse_match_pat_single(&mut self) -> Result<MatchPat, Diagnostic> {
        let pat = match self.cur().token.clone() {
            Token::Ident(s) if s == "_" => {
                self.bump();
                MatchPat::Wildcard
            }
            Token::Nil => {
                self.bump();
                MatchPat::Nil
            }
            Token::Some => {
                self.bump();
                let (name, _) = self.expect_ident("binding name")?;
                MatchPat::Some(name)
            }
            Token::Ok => {
                self.bump();
                let (name, _) = self.expect_ident("binding name")?;
                MatchPat::Ok(name)
            }
            Token::Err => {
                self.bump();
                let (name, _) = self.expect_ident("binding name")?;
                MatchPat::Err(name)
            }
            Token::Dot => {
                self.bump();
                let (variant, _) = self.expect_ident("enum variant name")?;
                if self.eat(&Token::LParen) {
                    let (binding, _) = self.expect_ident("payload binding name")?;
                    self.expect(&Token::RParen, "')'")?;
                    MatchPat::EnumPayload {
                        enum_name: None,
                        variant,
                        binding,
                    }
                } else {
                    MatchPat::DotEnum(variant)
                }
            }
            Token::Ident(ename) => {
                self.bump();
                self.expect(&Token::Dot, "'.'")?;
                let (variant, _) = self.expect_ident("enum variant name")?;
                if self.eat(&Token::LParen) {
                    let (binding, _) = self.expect_ident("payload binding name")?;
                    self.expect(&Token::RParen, "')'")?;
                    MatchPat::EnumPayload {
                        enum_name: Some(ename),
                        variant,
                        binding,
                    }
                } else {
                    MatchPat::QualEnum {
                        enum_name: ename,
                        variant,
                    }
                }
            }
            Token::Minus => {
                self.bump();
                match self.cur().token {
                    Token::Int(n) => {
                        self.bump();
                        MatchPat::Int(-n)
                    }
                    ref other => {
                        return Err(self.err_here(format!(
                            "expected integer in match pattern, found {:?}",
                            other
                        )))
                    }
                }
            }
            Token::Int(n) => {
                self.bump();
                MatchPat::Int(n)
            }
            Token::Bool(b) => {
                self.bump();
                MatchPat::Bool(b)
            }
            Token::Char(c) => {
                self.bump();
                MatchPat::Char(c)
            }
            ref other => {
                return Err(self.err_here(format!("unexpected match pattern {:?}", other)))
            }
        };
        Ok(pat)
    }

    fn parse_match_pat(&mut self) -> Result<MatchPat, Diagnostic> {
        let first = self.parse_match_pat_single()?;
        if !self.eat(&Token::Or) {
            return Ok(first);
        }
        let mut pats = vec![first];
        pats.push(self.parse_match_pat_single()?);
        while self.eat(&Token::Or) {
            pats.push(self.parse_match_pat_single()?);
        }
        for p in &pats {
            if matches!(
                p,
                MatchPat::Some(_)
                    | MatchPat::Ok(_)
                    | MatchPat::Err(_)
                    | MatchPat::EnumPayload { .. }
            ) {
                return Err(self.err_here("bindings are not allowed inside OR ('|') match patterns"));
            }
        }
        Ok(MatchPat::Or(pats))
    }

    fn parse_match(&mut self) -> Result<Stmt, Diagnostic> {
        let sp = self.span();
        self.expect(&Token::Match, "'match'")?;
        let value = self.parse_expr(false)?;
        self.expect(&Token::LBrace, "'{'")?;
        let mut arms = Vec::new();
        while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
            let asp = self.span();
            let pat = self.parse_match_pat()?;
            let guard = if self.eat(&Token::If) {
                Some(self.parse_expr(true)?)
            } else {
                None
            };
            self.expect(&Token::FatArrow, "'=>'")?;
            let body = if self.cur().token == Token::LBrace {
                self.parse_block()?
            } else {
                let expr = self.parse_binary(0, true, true)?;
                let stmt = if self.eat(&Token::Eq) {
                    let val = self.parse_expr(true)?;
                    Stmt::Assign {
                        target: expr,
                        value: val,
                        span: asp,
                    }
                } else {
                    Stmt::Expr(expr)
                };
                Block {
                    stmts: vec![stmt],
                    span: asp,
                }
            };
            self.eat(&Token::Comma);
            arms.push(MatchArm {
                pat,
                guard,
                body,
                span: asp,
            });
        }
        self.expect(&Token::RBrace, "'}'")?;
        Ok(Stmt::Match {
            value,
            arms,
            span: sp,
        })
    }

    fn parse_if(&mut self) -> Result<Stmt, Diagnostic> {
        let sp = self.span();
        self.expect(&Token::If, "'if'")?;
        if self.eat(&Token::Let) {
            let is_mut = self.eat(&Token::Mut);
            let kind = if self.eat(&Token::Ok) {
                IfLetKind::Ok
            } else if self.eat(&Token::Err) {
                IfLetKind::Err
            } else {
                IfLetKind::Optional
            };
            let (name, _) = self.expect_ident("binding name")?;
            self.expect(&Token::Eq, "'='")?;
            let value = self.parse_expr(false)?;
            let body = self.parse_block()?;
            if self.cur().token == Token::Else {
                return Err(self.err_here("'else' is not allowed after 'if let'"));
            }
            return Ok(Stmt::IfLet {
                is_mut,
                kind,
                name,
                value,
                body,
                span: sp,
            });
        }
        let cond = self.parse_expr(false)?;
        let then_block = self.parse_block()?;
        let else_block = if self.eat(&Token::Else) {
            if self.cur().token == Token::If {
                let nested = self.parse_if()?;
                let nsp = match &nested {
                    Stmt::If { span, .. } | Stmt::IfLet { span, .. } => *span,
                    _ => sp,
                };
                Some(Block {
                    stmts: vec![nested],
                    span: nsp,
                })
            } else {
                Some(self.parse_block()?)
            }
        } else {
            None
        };
        Ok(Stmt::If {
            cond,
            then_block,
            else_block,
            span: sp,
        })
    }

    fn parse_expr(&mut self, allow_struct: bool) -> Result<Expr, Diagnostic> {
        self.parse_binary(0, allow_struct, false)
    }

    fn bin_prec(tok: &Token) -> Option<(u8, BinOp)> {
        let (p, op) = match tok {
            Token::OrOr => (1, BinOp::Or),
            Token::AndAnd => (2, BinOp::And),
            Token::Or => (3, BinOp::BitOr),
            Token::Caret => (4, BinOp::BitXor),
            Token::And => (5, BinOp::BitAnd),
            Token::EqEq => (6, BinOp::Eq),
            Token::BangEq => (6, BinOp::Ne),
            Token::Lt => (7, BinOp::Lt),
            Token::LtEq => (7, BinOp::Le),
            Token::Gt => (7, BinOp::Gt),
            Token::GtEq => (7, BinOp::Ge),
            Token::Shl => (8, BinOp::Shl),
            Token::Shr => (8, BinOp::Shr),
            Token::Plus => (9, BinOp::Add),
            Token::Minus => (9, BinOp::Sub),
            Token::Star => (10, BinOp::Mul),
            Token::Slash => (10, BinOp::Div),
            Token::Percent => (10, BinOp::Mod),
            Token::StarStar => (11, BinOp::Pow),
            _ => return None,
        };
        Some((p, op))
    }

    fn parse_binary(
        &mut self,
        min_prec: u8,
        allow_struct: bool,
        stop_at_eq: bool,
    ) -> Result<Expr, Diagnostic> {
        let mut lhs = self.parse_unary(allow_struct)?;
        loop {
            if self.cur().token == Token::Eq {
                if stop_at_eq {
                    break;
                }
                return Err(self.err_here("assignment is only allowed as a statement"));
            }
            if self.cur().token == Token::OrElse {
                if min_prec > 0 {
                    break;
                }
                let sp = lhs.span;
                self.bump();
                let rhs = self.parse_binary(0, allow_struct, false)?;
                lhs = Expr {
                    id: self.next_id(),
                    kind: ExprKind::OrElse {
                        lhs: Box::new(lhs),
                        rhs: Box::new(rhs),
                    },
                    span: sp,
                };
                continue;
            }
            if self.cur().token == Token::In && min_prec <= 7 {
                let sp = lhs.span;
                self.bump();
                let start = self.parse_binary(8, allow_struct, false)?;
                self.expect(&Token::DotDot, "'..'")?;
                let end = self.parse_binary(8, allow_struct, false)?;
                lhs = Expr {
                    id: self.next_id(),
                    kind: ExprKind::InRange {
                        value: Box::new(lhs),
                        start: Box::new(start),
                        end: Box::new(end),
                    },
                    span: sp,
                };
                continue;
            }
            let Some((prec, op)) = Self::bin_prec(&self.cur().token) else {
                break;
            };
            if prec < min_prec {
                break;
            }
            if op.is_comparison()
                && matches!(
                    lhs.kind,
                    ExprKind::Binary { op: lhs_op, .. } if lhs_op.is_comparison()
                )
            {
                return Err(self.err_here("comparison chaining is not allowed"));
            }
            let sp = lhs.span;
            self.bump();
            let next_min = if op == BinOp::Pow { prec } else { prec + 1 };
            let rhs = self.parse_binary(next_min, allow_struct, false)?;
            if op.is_comparison()
                && matches!(
                    rhs.kind,
                    ExprKind::Binary { op: rhs_op, .. } if rhs_op.is_comparison()
                )
            {
                return Err(self.err_here("comparison chaining is not allowed"));
            }
            lhs = Expr {
                id: self.next_id(),
                kind: ExprKind::Binary {
                    op,
                    lhs: Box::new(lhs),
                    rhs: Box::new(rhs),
                },
                span: sp,
            };
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self, allow_struct: bool) -> Result<Expr, Diagnostic> {
        let sp = self.span();
        let op = match self.cur().token {
            Token::Bang => Some(UnOp::Not),
            Token::Minus => Some(UnOp::Neg),
            Token::Mov => Some(UnOp::Mov),
            Token::Some => Some(UnOp::Some),
            Token::Ok => Some(UnOp::Ok),
            Token::Err => Some(UnOp::Err),
            _ => None,
        };
        if let Some(op) = op {
            self.bump();
            let expr = self.parse_unary(allow_struct)?;
            return Ok(Expr {
                id: self.next_id(),
                kind: ExprKind::Unary {
                    op,
                    expr: Box::new(expr),
                },
                span: sp,
            });
        }
        self.parse_postfix(allow_struct)
    }

    fn parse_postfix(&mut self, allow_struct: bool) -> Result<Expr, Diagnostic> {
        let mut expr = self.parse_primary(allow_struct)?;
        loop {
            let sp = expr.span;
            if self.eat(&Token::LParen) {
                let (mut args, arg_names) = self.parse_args()?;
                if let ExprKind::Ident(ref name) = expr.kind {
                    if (name == "print" || name == "println") && !args.is_empty() {
                        if let ExprKind::Str(raw) = args[0].kind.clone() {
                            if raw.contains('{') || raw.contains('}') {
                                let parts = self.split_interp(&raw, args[0].span)?;
                                args[0] = Expr {
                                    id: self.next_id(),
                                    kind: ExprKind::FStr(parts),
                                    span: args[0].span,
                                };
                            }
                        }
                    }
                }
                expr = Expr {
                    id: self.next_id(),
                    kind: ExprKind::Call {
                        callee: Box::new(expr),
                        args,
                        arg_names,
                    },
                    span: sp,
                };
            } else if self.eat(&Token::Dot) {
                let (field, _) = self.expect_ident("field or method name")?;
                expr = Expr {
                    id: self.next_id(),
                    kind: ExprKind::Field {
                        base: Box::new(expr),
                        field,
                    },
                    span: sp,
                };
            } else if self.eat(&Token::LBracket) {
                let index = self.parse_expr(true)?;
                self.expect(&Token::RBracket, "']'")?;
                expr = Expr {
                    id: self.next_id(),
                    kind: ExprKind::Index {
                        base: Box::new(expr),
                        index: Box::new(index),
                    },
                    span: sp,
                };
            } else if self.eat(&Token::As) {
                let ty = self.parse_type()?;
                expr = Expr {
                    id: self.next_id(),
                    kind: ExprKind::Cast {
                        expr: Box::new(expr),
                        ty,
                    },
                    span: sp,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_args(&mut self) -> Result<(Vec<Expr>, Vec<Option<String>>), Diagnostic> {
        let mut args = Vec::new();
        let mut names = Vec::new();
        let mut seen_named = false;
        if self.cur().token != Token::RParen {
            loop {
                let label = if let Token::Ident(name) = self.cur().token.clone() {
                    if self.peek(1).token == Token::Colon {
                        self.bump();
                        self.bump();
                        seen_named = true;
                        Some(name)
                    } else {
                        if seen_named {
                            return Err(self.err_here(
                                "positional argument cannot follow named argument",
                            ));
                        }
                        None
                    }
                } else {
                    if seen_named {
                        return Err(self.err_here(
                            "positional argument cannot follow named argument",
                        ));
                    }
                    None
                };
                args.push(self.parse_expr(true)?);
                names.push(label);
                if !self.eat(&Token::Comma) {
                    break;
                }
            }
        }
        self.expect(&Token::RParen, "')'")?;
        Ok((args, names))
    }

    fn parse_primary(&mut self, allow_struct: bool) -> Result<Expr, Diagnostic> {
        let sp = self.span();
        match self.cur().token.clone() {
            Token::Int(n) => {
                self.bump();
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::Int(n),
                    span: sp,
                })
            }
            Token::TypedInt(n, ty_name) => {
                self.bump();
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::Cast {
                        expr: Box::new(Expr {
                            id: self.next_id(),
                            kind: ExprKind::Int(n),
                            span: sp,
                        }),
                        ty: TypeRef {
                            kind: TypeKind::Named {
                                name: ty_name,
                                args: vec![],
                            },
                            optional: false,
                            span: sp,
                        },
                    },
                    span: sp,
                })
            }
            Token::Float(f) => {
                self.bump();
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::Float(f),
                    span: sp,
                })
            }
            Token::TypedFloat(f, ty_name) => {
                self.bump();
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::Cast {
                        expr: Box::new(Expr {
                            id: self.next_id(),
                            kind: ExprKind::Float(f),
                            span: sp,
                        }),
                        ty: TypeRef {
                            kind: TypeKind::Named {
                                name: ty_name,
                                args: vec![],
                            },
                            optional: false,
                            span: sp,
                        },
                    },
                    span: sp,
                })
            }
            Token::Char(c) => {
                self.bump();
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::Char(c),
                    span: sp,
                })
            }
            Token::Str(s) => {
                self.bump();
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::Str(s),
                    span: sp,
                })
            }
            Token::FStr(raw) => {
                self.bump();
                let parts = self.split_interp(&raw, sp)?;
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::FStr(parts),
                    span: sp,
                })
            }
            Token::Bool(b) => {
                self.bump();
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::Bool(b),
                    span: sp,
                })
            }
            Token::Dot => {
                self.bump();
                let (variant, _) = self.expect_ident("enum variant name")?;
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::DotEnum(variant),
                    span: sp,
                })
            }
            Token::Match => {
                self.bump();
                let value = self.parse_expr(false)?;
                self.expect(&Token::LBrace, "'{'")?;
                let mut arms = Vec::new();
                while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
                    let asp = self.span();
                    let pat = self.parse_match_pat()?;
                    let guard = if self.eat(&Token::If) {
                        Some(self.parse_expr(true)?)
                    } else {
                        None
                    };
                    self.expect(&Token::FatArrow, "'=>'")?;
                    let arm_val = self.parse_expr(true)?;
                    self.eat(&Token::Comma);
                    arms.push(MatchExprArm {
                        pat,
                        guard,
                        value: arm_val,
                        span: asp,
                    });
                }
                self.expect(&Token::RBrace, "'}'")?;
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::Match {
                        value: Box::new(value),
                        arms,
                    },
                    span: sp,
                })
            }
            Token::Nil => {
                self.bump();
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::Nil,
                    span: sp,
                })
            }
            Token::SelfKw => {
                self.bump();
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::Ident("self".into()),
                    span: sp,
                })
            }
            Token::Super => {
                self.bump();
                self.expect(&Token::Dot, "'.'")?;
                let (method, _) = self.expect_ident("super method name")?;
                self.expect(&Token::LParen, "'('")?;
                let (args, _) = self.parse_args()?;
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::SuperCall { method, args },
                    span: sp,
                })
            }
            Token::Ident(name) => {
                self.bump();
                if allow_struct && self.cur().token == Token::LBrace {
                    self.bump();
                    let fields = self.parse_field_inits()?;
                    Ok(Expr {
                        id: self.next_id(),
                        kind: ExprKind::ObjLit {
                            name,
                            type_args: Vec::new(),
                            fields,
                        },
                        span: sp,
                    })
                } else {
                    Ok(Expr {
                        id: self.next_id(),
                        kind: ExprKind::Ident(name),
                        span: sp,
                    })
                }
            }
            Token::LBracket => {
                self.bump();
                let mut elems = Vec::new();
                if self.cur().token != Token::RBracket {
                    loop {
                        elems.push(self.parse_expr(true)?);
                        if !self.eat(&Token::Comma) {
                            break;
                        }
                    }
                }
                self.expect(&Token::RBracket, "']'")?;
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::ArrayLit(elems),
                    span: sp,
                })
            }
            Token::At => {
                self.bump();
                let (attr, _) = self.expect_ident("attribute name")?;
                if attr != "raw" {
                    return Err(self.err(sp, format!("unexpected attribute '@{}'", attr)));
                }
                let raw = self.parse_raw_block(sp, true)?;
                if raw.ret_ty.is_none() {
                    return Err(self.err(sp, "@raw expression requires '-> Type'"));
                }
                Ok(Expr {
                    id: self.next_id(),
                    kind: ExprKind::RawExpr(raw),
                    span: sp,
                })
            }
            Token::LParen => {
                self.bump();
                let first = self.parse_expr(true)?;
                if self.eat(&Token::Comma) {
                    let mut elems = vec![first];
                    elems.push(self.parse_expr(true)?);
                    while self.eat(&Token::Comma) {
                        elems.push(self.parse_expr(true)?);
                    }
                    self.expect(&Token::RParen, "')'")?;
                    if elems.len() > 3 {
                        return Err(self.err(sp, "tuple literal supports 2 or 3 elements"));
                    }
                    Ok(Expr {
                        id: self.next_id(),
                        kind: ExprKind::Tuple(elems),
                        span: sp,
                    })
                } else {
                    self.expect(&Token::RParen, "')'")?;
                    Ok(first)
                }
            }
            Token::Or | Token::OrOr => {
                let mut params = Vec::new();
                if self.eat(&Token::OrOr) {
                    // zero-argument lambda: || ...
                } else {
                    self.bump(); // consume '|'
                    while self.cur().token != Token::Or && self.cur().token != Token::Eof {
                        params.push(self.parse_param()?);
                        if !self.eat(&Token::Comma) {
                            break;
                        }
                    }
                    self.expect(&Token::Or, "'|'")?;
                }
                let ret_ty = if self.eat(&Token::Arrow) {
                    Some(self.parse_type()?)
                } else {
                    None
                };
                if self.cur().token == Token::LBrace {
                    let b = self.parse_block()?;
                    Ok(Expr {
                        id: self.next_id(),
                        kind: ExprKind::Lambda {
                            params,
                            ret_ty,
                            expr_body: None,
                            block_body: Some(b),
                        },
                        span: sp,
                    })
                } else {
                    let e = self.parse_expr(true)?;
                    Ok(Expr {
                        id: self.next_id(),
                        kind: ExprKind::Lambda {
                            params,
                            ret_ty,
                            expr_body: Some(Box::new(e)),
                            block_body: None,
                        },
                        span: sp,
                    })
                }
            }
            other => Err(self.err(sp, format!("unexpected expression token {:?}", other))),
        }
    }

    fn split_interp(&mut self, raw: &str, span: Span) -> Result<Vec<InterpPart>, Diagnostic> {
        let mut parts = Vec::new();
        let mut text = String::new();
        let chars: Vec<char> = raw.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            match chars[i] {
                '{' => {
                    if i + 1 < chars.len() && chars[i + 1] == '{' {
                        text.push('{');
                        i += 2;
                        continue;
                    }
                    if !text.is_empty() {
                        parts.push(InterpPart::Text(std::mem::take(&mut text)));
                    }
                    i += 1;
                    let mut depth = 1usize;
                    let mut expr_src = String::new();
                    while i < chars.len() && depth > 0 {
                        match chars[i] {
                            '{' => {
                                depth += 1;
                                expr_src.push('{');
                            }
                            '}' => {
                                depth -= 1;
                                if depth > 0 {
                                    expr_src.push('}');
                                }
                            }
                            c => expr_src.push(c),
                        }
                        i += 1;
                    }
                    if depth != 0 {
                        return Err(self.err(span, "unterminated '{' in interpolated string"));
                    }
                    let toks = crate::lexer::Lexer::new(self.file, &expr_src).tokenize()?;
                    let mut sub = Parser::new(self.file, &expr_src, toks);
                    sub.next_expr_id = self.next_expr_id;
                    let ex = sub.parse_expr(true)?;
                    self.next_expr_id = sub.next_expr_id;
                    parts.push(InterpPart::Expr(ex));
                }
                '}' => {
                    if i + 1 < chars.len() && chars[i + 1] == '}' {
                        text.push('}');
                        i += 2;
                        continue;
                    }
                    return Err(self.err(span, "unmatched '}' in interpolated string"));
                }
                c => {
                    text.push(c);
                    i += 1;
                }
            }
        }
        if !text.is_empty() {
            parts.push(InterpPart::Text(text));
        }
        Ok(parts)
    }

    fn parse_field_inits(&mut self) -> Result<Vec<FieldInit>, Diagnostic> {
        let mut fields = Vec::new();
        while self.cur().token != Token::RBrace && self.cur().token != Token::Eof {
            let (fname, fsp) = self.expect_ident("field name")?;
            let value = if self.eat(&Token::Colon) {
                self.parse_expr(true)?
            } else {
                Expr {
                    id: self.next_id(),
                    kind: ExprKind::Ident(fname.clone()),
                    span: fsp,
                }
            };
            fields.push(FieldInit {
                name: fname,
                value,
                span: fsp,
            });
            if !self.eat(&Token::Comma) && self.cur().token != Token::RBrace {
                return Err(self.err_here("expected ',' or '}' in struct literal"));
            }
        }
        self.expect(&Token::RBrace, "'}'")?;
        Ok(fields)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;

    fn parse_ok(src: &str) -> Program {
        let tokens = Lexer::new("test.cib", src).tokenize().unwrap();
        Parser::new("test.cib", src, tokens).parse_program().unwrap()
    }

    fn parse_err(src: &str) -> Diagnostic {
        let tokens = Lexer::new("test.cib", src).tokenize().unwrap();
        Parser::new("test.cib", src, tokens)
            .parse_program()
            .unwrap_err()
    }

    #[test]
    fn parse_full_language_features() {
        let src = r#"
import math;
const MAX: usize = 4;
enum Err { None = 0, Fail }
@raw { #include <stdio.h> }
struct Box[T] {
    val: T;
    destroy { }
}
impl[T] Box[T] {
    fn get(brw self) -> i32 { return 0; }
}
inline fn add(brw a: i32, mut b: i32) -> i32 {
    var arr: [3]i32 = [1, 2, 3];
    let r: i32 = @raw(brw a) -> i32 { return a * 2; };
    b = arr[0] + r;
    return a + b;
}
fn main() -> i32 { return 0; }
"#;
        // Note: `brw self` isn't valid syntax; use `self` in impl method.
        let src = src.replace("brw self", "self");
        let prog = parse_ok(&src);
        assert_eq!(prog.items.len(), 8);
    }

    #[test]
    fn reject_comparison_chaining() {
        let err = parse_err("fn main() -> i32 { let b = 1 < 2 < 3; return 0; }");
        assert_eq!(err.code, "E1002");
    }

    #[test]
    fn reject_assign_in_expr() {
        let err = parse_err("fn main() -> i32 { var x = 0; let z = (x = 3); return 0; }");
        assert_eq!(err.code, "E1002");
    }

    #[test]
    fn reject_missing_braces() {
        let err = parse_err("fn main() -> i32 { if true return 1; return 0; }");
        assert_eq!(err.code, "E1002");
    }

    #[test]
    fn reject_multiple_inheritance() {
        let err = parse_err("struct A: B, C { }");
        assert_eq!(err.code, "E1002");
    }

    #[test]
    fn reject_else_after_if_let() {
        let err = parse_err("fn main() -> i32 { let x: i32? = nil; if let v = x { } else { } return 0; }");
        assert_eq!(err.code, "E1002");
    }

    #[test]
    fn parse_all_example_fixtures() {
        for dir in ["../examples/pass", "../examples/fail"] {
            let entries = std::fs::read_dir(dir).unwrap();
            for entry in entries {
                let path = entry.unwrap().path();
                if path.extension().and_then(|e| e.to_str()) != Some("cib") {
                    continue;
                }
                let src = std::fs::read_to_string(&path).unwrap();
                let name = path.display().to_string();
                let tokens = Lexer::new(&name, &src).tokenize().unwrap();
                Parser::new(&name, &src, tokens)
                    .parse_program()
                    .unwrap_or_else(|e| panic!("failed to parse {}: {}", name, e));
            }
        }
    }
}
