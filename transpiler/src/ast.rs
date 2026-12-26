#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

impl Span {
    pub fn new(line: usize, col: usize) -> Self {
        Self { line, col }
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub items: Vec<Item>,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Import {
        name: String,
        alias: Option<String>,
        items: Vec<String>,
        span: Span,
    },
    Const(ConstDecl),
    Enum(EnumDecl),
    Struct(StructDecl),
    Trait(TraitDecl),
    Impl(ImplDecl),
    Fn(FnDecl),
    Test {
        name: String,
        body: Block,
        span: Span,
    },
    Raw(RawBlock),
    Link { lib: String, span: Span },
    Header { path: String, span: Span },
    ExternType { name: String, span: Span },
    ExternStruct { name: String, fields: Vec<FieldDecl>, span: Span },
    ExternFn(ExternFnDecl),
    Cfg { cond: String, item: Box<Item>, span: Span },
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct ConstDecl {
    pub is_pub: bool,
    pub name: String,
    pub ty: TypeRef,
    pub value: Expr,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct EnumDecl {
    pub is_pub: bool,
    pub name: String,
    pub variants: Vec<EnumVariant>,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct EnumVariant {
    pub name: String,
    pub payload: Option<TypeRef>,
    pub value: Option<i64>,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct WhereBound {
    pub param: String,
    pub bound: String,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct StructDecl {
    pub is_pub: bool,
    pub is_copy: bool,
    pub name: String,
    pub type_params: Vec<String>,
    pub where_bounds: Vec<WhereBound>,
    pub super_name: Option<String>,
    pub fields: Vec<FieldDecl>,
    pub destroy: Option<Block>,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct FieldDecl {
    pub name: String,
    pub ty: TypeRef,
    pub default: Option<Expr>,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct TraitMethod {
    pub name: String,
    pub params: Vec<Param>,
    pub ret_ty: Option<TypeRef>,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct TraitDecl {
    pub is_pub: bool,
    pub name: String,
    pub methods: Vec<TraitMethod>,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct ImplDecl {
    pub type_params: Vec<String>,
    pub where_bounds: Vec<WhereBound>,
    pub trait_name: Option<String>,
    pub target_name: String,
    pub target_args: Vec<TypeRef>,
    pub methods: Vec<FnDecl>,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct ExternFnDecl {
    pub is_realtime: bool,
    pub name: String,
    pub params: Vec<Param>,
    pub ret_ty: Option<TypeRef>,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct FnDecl {
    pub is_pub: bool,
    pub is_inline: bool,
    pub is_realtime: bool,
    pub name: String,
    pub type_params: Vec<String>,
    pub where_bounds: Vec<WhereBound>,
    pub params: Vec<Param>,
    pub ret_ty: Option<TypeRef>,
    pub body: Block,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamKind {
    Value,
    Brw,
    Mut,
    SelfRef,
    SelfMut,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub kind: ParamKind,
    pub name: String,
    pub ty: Option<TypeRef>,
    pub default_val: Option<Expr>,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct TypeRef {
    pub kind: TypeKind,
    pub optional: bool,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub enum TypeKind {
    Named { name: String, args: Vec<TypeRef> },
    Array { elem: Box<TypeRef>, len: u64 },
    Tuple(Vec<TypeRef>),
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawCapMode {
    Val,
    Mov,
    Mut,
    Brw,
    Out,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct RawCap {
    pub mode: RawCapMode,
    pub name: String,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct RawBlock {
    pub captures: Vec<RawCap>,
    pub ret_ty: Option<TypeRef>,
    pub body: String,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IfLetKind {
    Optional,
    Ok,
    Err,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub enum MatchPat {
    Wildcard,
    Nil,
    Some(String),
    Ok(String),
    Err(String),
    DotEnum(String),
    QualEnum { enum_name: String, variant: String },
    EnumPayload {
        enum_name: Option<String>,
        variant: String,
        binding: String,
    },
    Int(i128),
    Bool(bool),
    Char(char),
    Or(Vec<MatchPat>),
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pat: MatchPat,
    pub guard: Option<Expr>,
    pub body: Block,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Let {
        is_var: bool,
        name: String,
        ty: Option<TypeRef>,
        init: Expr,
        span: Span,
    },
    LetTuple {
        is_var: bool,
        names: Vec<String>,
        init: Expr,
        span: Span,
    },
    LetOrElse {
        is_var: bool,
        name: String,
        ty: Option<TypeRef>,
        value: Expr,
        diverge: Box<Stmt>,
        span: Span,
    },
    LetElseErr {
        is_var: bool,
        name: String,
        ty: Option<TypeRef>,
        value: Expr,
        err_name: String,
        body: Block,
        span: Span,
    },
    Borrow {
        is_mut: bool,
        name: String,
        init: Expr,
        span: Span,
    },
    Assign {
        target: Expr,
        value: Expr,
        span: Span,
    },
    Expr(Expr),
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Break(Span),
    Continue(Span),
    If {
        cond: Expr,
        then_block: Block,
        else_block: Option<Block>,
        span: Span,
    },
    IfLet {
        is_mut: bool,
        kind: IfLetKind,
        name: String,
        value: Expr,
        body: Block,
        span: Span,
    },
    While {
        cond: Expr,
        body: Block,
        span: Span,
    },
    For {
        var: String,
        start: Expr,
        end: Expr,
        inclusive: bool,
        body: Block,
        span: Span,
    },
    ForEach {
        index_var: Option<String>,
        is_mut: bool,
        var: String,
        iter: Expr,
        body: Block,
        span: Span,
    },
    Defer {
        body: Block,
        span: Span,
    },
    Match {
        value: Expr,
        arms: Vec<MatchArm>,
        span: Span,
    },
    Block(Block),
    Raw(RawBlock),
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Pow,
    Div,
    Mod,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    And,
    Or,
    BitAnd,
    BitOr,
    BitXor,
    Shl,
    Shr,
}

impl BinOp {
    #[allow(dead_code)]
    pub fn is_comparison(self) -> bool {
        matches!(
            self,
            Self::Eq | Self::Ne | Self::Lt | Self::Le | Self::Gt | Self::Ge
        )
    }
}

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Not,
    Neg,
    Mov,
    Some,
    Ok,
    Err,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub id: u32,
    pub kind: ExprKind,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct MatchExprArm {
    pub pat: MatchPat,
    pub guard: Option<Expr>,
    pub value: Expr,
    pub span: Span,
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub enum InterpPart {
    Text(String),
    Expr(Expr),
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Int(i128),
    Float(f64),
    Char(char),
    Str(String),
    FStr(Vec<InterpPart>),
    Bool(bool),
    Nil,
    Ident(String),
    Unary {
        op: UnOp,
        expr: Box<Expr>,
    },
    Binary {
        op: BinOp,
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    OrElse {
        lhs: Box<Expr>,
        rhs: Box<Expr>,
    },
    InRange {
        value: Box<Expr>,
        start: Box<Expr>,
        end: Box<Expr>,
    },
    DotEnum(String),
    Match {
        value: Box<Expr>,
        arms: Vec<MatchExprArm>,
    },
    Cast {
        expr: Box<Expr>,
        ty: TypeRef,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
        arg_names: Vec<Option<String>>,
    },
    SuperCall {
        method: String,
        args: Vec<Expr>,
    },
    Field {
        base: Box<Expr>,
        field: String,
    },
    Index {
        base: Box<Expr>,
        index: Box<Expr>,
    },
    ObjLit {
        name: String,
        type_args: Vec<TypeRef>,
        fields: Vec<FieldInit>,
    },
    ArrayLit(Vec<Expr>),
    Tuple(Vec<Expr>),
    Lambda {
        params: Vec<Param>,
        ret_ty: Option<TypeRef>,
        expr_body: Option<Box<Expr>>,
        block_body: Option<Block>,
    },
    RawExpr(RawBlock),
}

#[allow(dead_code)]
#[derive(Debug, Clone, PartialEq)]
pub struct FieldInit {
    pub name: String,
    pub value: Expr,
    pub span: Span,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn construct_core_ast_nodes() {
        let sp = Span::new(1, 1);
        let prog = Program {
            items: vec![
                Item::Import {
                    name: "math".into(),
                    alias: None,
                    items: vec![],
                    span: sp,
                },
                Item::Enum(EnumDecl {
                    is_pub: false,
                    name: "Err".into(),
                    variants: vec![EnumVariant {
                        name: "None".into(),
                        payload: None,
                        value: Some(0),
                        span: sp,
                    }],
                    span: sp,
                }),
                Item::Struct(StructDecl {
                    is_pub: false,
                    is_copy: false,
                    name: "Res".into(),
                    type_params: vec!["T".into()],
                    where_bounds: vec![],
                    super_name: None,
                    fields: vec![FieldDecl {
                        name: "val".into(),
                        ty: TypeRef {
                            kind: TypeKind::Named {
                                name: "T".into(),
                                args: vec![],
                            },
                            optional: false,
                            span: sp,
                        },
                        default: None,
                        span: sp,
                    }],
                    destroy: Some(Block { stmts: vec![], span: sp }),
                    span: sp,
                }),
                Item::Raw(RawBlock {
                    captures: vec![RawCap {
                        mode: RawCapMode::Brw,
                        name: "x".into(),
                        span: sp,
                    }],
                    ret_ty: None,
                    body: "{ }".into(),
                    span: sp,
                }),
            ],
        };
        assert_eq!(prog.items.len(), 4);
        assert!(BinOp::Lt.is_comparison());
        assert!(!BinOp::Add.is_comparison());
    }
}
