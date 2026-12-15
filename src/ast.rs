#[derive(Debug, Clone, PartialEq)]
pub enum TypeExpr {
    Named(String),
    Array(Box<TypeExpr>),
    Tuple(Vec<TypeExpr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    EqualEqual,
    BangEqual,
    Greater,
    GreaterEqual,
    Less,
    LessEqual,
    And,
    Or,
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Mod,
    Pow,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AssignOp {
    Assign,
    Add,
    Sub,
    Mul,
    Div,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Param {
    pub name: String,
    pub type_annotation: Option<TypeExpr>,
    pub optional: bool,
    pub variadic: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportStarKind {
    All,
    Funcs,
    Vars,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImportKind {
    Named(String),
    Star,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AssignTarget {
    Name(String),
    Member {
        object: Expr,
        field: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    String(String),
    Number(i64),
    Float(f64),
    Bool(bool),
    Null,
    Identifier(String),
    Array(Vec<Expr>),
    Tuple(Vec<Expr>),
    Object {
        fields: Vec<(String, Expr)>,
    },
    Index {
        object: Box<Expr>,
        index: Box<Expr>,
    },
    Member {
        object: Box<Expr>,
        field: String,
    },
    UnaryNeg(Box<Expr>),
    UnaryNot(Box<Expr>),
    Binary {
        left: Box<Expr>,
        op: BinaryOp,
        right: Box<Expr>,
    },
    Ternary {
        condition: Box<Expr>,
        then_expr: Box<Expr>,
        else_expr: Box<Expr>,
    },
    Call {
        callee: Box<Expr>,
        args: Vec<Expr>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Expr(Expr),
    Var {
        name: String,
        mutable: bool,
        type_annotation: Option<TypeExpr>,
        initializer: Expr,
        exported: bool,
    },
    Assign {
        target: AssignTarget,
        op: AssignOp,
        value: Expr,
    },
    Interface {
        name: String,
        free: bool,
        fields: Vec<(String, TypeExpr)>,
    },
    For {
        index_name: Option<String>,
        item_name: String,
        iterable: Expr,
        body: Vec<Stmt>,
    },
    While {
        condition: Expr,
        index_name: Option<String>,
        body: Vec<Stmt>,
    },
    If {
        condition: Expr,
        then_body: Vec<Stmt>,
        elifs: Vec<(Expr, Vec<Stmt>)>,
        else_body: Option<Vec<Stmt>>,
    },
    Break,
    Continue,
    Return(Option<Expr>),
    Func {
        name: String,
        params: Vec<Param>,
        return_type: Option<TypeExpr>,
        body: Vec<Stmt>,
        exported: bool,
    },
    ExportStar(ExportStarKind),
    ExportName(String),
    Import {
        kind: ImportKind,
        path: String,
        alias: String,
    },
    BuiltinDecl {
        name: String,
        params: Vec<Param>,
        return_type: Option<TypeExpr>,
    },
    Read {
        path: String,
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    pub statements: Vec<Stmt>,
}
