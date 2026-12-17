/// 1-based source location range (end is exclusive column on `end_line`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub column: usize,
    pub end_line: usize,
    pub end_column: usize,
}

impl Span {
    pub fn new(line: usize, column: usize, end_line: usize, end_column: usize) -> Self {
        Self {
            line,
            column,
            end_line,
            end_column,
        }
    }

    /// Single-character span at `line`:`column`.
    pub fn at(line: usize, column: usize) -> Self {
        Self::new(line, column, line, column.saturating_add(1))
    }

    /// Span covering `len` characters starting at the token.
    pub fn from_token_len(line: usize, column: usize, len: usize) -> Self {
        let end_column = column.saturating_add(len.max(1));
        Self::new(line, column, line, end_column)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TypeExpr {
    Named(String),
    Array(Box<TypeExpr>),
    Map {
        key: Box<TypeExpr>,
        value: Box<TypeExpr>,
    },
    Tuple(Vec<TypeExpr>),
    Union(Vec<TypeExpr>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinaryOp {
    EqualEqual,
    BangEqual,
    Greater,
    GreaterEqual,
    Less,
    LessEqual,
    In,
    And,
    Or,
    NullCoalesce,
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
    /// Evaluated at call time when the argument is omitted (`name = expr`).
    pub default: Option<Expr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportStarKind {
    All,
    Funcs,
    Vars,
    Interfaces,
    Types,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImportKind {
    Named(String),
    Star,
    /// `import i:Name from "path"` — interface type import.
    Interface(String),
    /// `import t:Name from "path"` — type alias import.
    TypeAlias(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum AssignTarget {
    Name(String),
    Member {
        object: Expr,
        field: String,
    },
    Index {
        object: Expr,
        index: Expr,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum InterpPart {
    Text(String),
    Expr(Expr),
}

/// Element of an array literal: a value or `...expr` spread.
#[derive(Debug, Clone, PartialEq)]
pub enum ArrayElem {
    Expr(Expr),
    Spread(Expr),
}

/// Field of an object literal: `key: value` or `...expr` spread.
#[derive(Debug, Clone, PartialEq)]
pub enum ObjectField {
    Field(String, Expr),
    Spread(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    String(String),
    /// `f"Hello, {name}!"` — text segments mixed with evaluated expressions.
    Interpolated(Vec<InterpPart>),
    Number(i64),
    Float(f64),
    Bool(bool),
    Null,
    Identifier(String),
    Array(Vec<ArrayElem>),
    Tuple(Vec<Expr>),
    Object {
        fields: Vec<ObjectField>,
    },
    Map {
        entries: Vec<(Expr, Expr)>,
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
    /// `expr like Type` — runtime conversion / coercion to `Type`.
    Like {
        value: Box<Expr>,
        ty: TypeExpr,
    },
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
    Lambda {
        params: Vec<Param>,
        return_type: Option<TypeExpr>,
        body: Vec<Stmt>,
        is_async: bool,
    },
    /// `await expr`
    Await(Box<Expr>),
    /// `super(...)` or `super.method(...)`. `method == None` means parent constructor.
    SuperCall {
        method: Option<String>,
        args: Vec<Expr>,
    },
}

/// Pattern used by `var`/`const` and `for` destructuring.
#[derive(Debug, Clone, PartialEq)]
pub enum BindingPattern {
    Name(String),
    Tuple(Vec<BindingPattern>),
    Object(Vec<(String, BindingPattern)>),
}

/// Binders for `for` loops.
#[derive(Debug, Clone, PartialEq)]
pub enum ForBinders {
    Item(String),
    IndexItem {
        index: String,
        item: String,
    },
    Destructure(BindingPattern),
}

#[derive(Debug, Clone, PartialEq)]
pub enum CasePattern {
    /// Equality against an evaluated expression.
    Value(Expr),
    /// Matches anything; no binding.
    Wildcard,
    /// Matches anything and binds the scrutinee to `name` (`?name`).
    Capture(String),
    /// Positional patterns; `soft` means at least one concrete position must match.
    Tuple {
        elements: Vec<CasePattern>,
        soft: bool,
    },
    /// Object field patterns (`{ name: pat }` / shorthand `{ name }` → capture).
    Object {
        fields: Vec<(String, CasePattern)>,
    },
    /// All scrutinees numeric and their sum equals the expression.
    Sum(Expr),
    /// All scrutinees numeric and their product equals the expression.
    Multiply(Expr),
}

#[derive(Debug, Clone, PartialEq)]
pub struct MatchArm {
    pub pattern: CasePattern,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TryCatch {
    /// Bound name from `catch(name)`; `None` for bare `catch`.
    pub name: Option<String>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Private,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlueprintField {
    pub visibility: Visibility,
    pub name: String,
    pub type_annotation: Option<TypeExpr>,
    pub initializer: Expr,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlueprintMethod {
    pub visibility: Visibility,
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<TypeExpr>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BlueprintParent {
    pub name: String,
    /// `true` when declared as `Parent:*` — child methods may access parent privates.
    pub inherit_private: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DataBlueprintField {
    pub name: String,
    pub optional: bool,
    pub public: bool,
    pub type_annotation: TypeExpr,
}

/// One enum member. `value` is `None` when bare (`Blue`); the runtime uses the member name as a string.
#[derive(Debug, Clone, PartialEq)]
pub struct EnumVariant {
    pub name: String,
    pub value: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Stmt {
    Expr(Expr),
    Var {
        pattern: BindingPattern,
        mutable: bool,
        type_annotation: Option<TypeExpr>,
        initializer: Expr,
        exported: bool,
        global: bool,
        span: Span,
    },
    Assign {
        target: AssignTarget,
        op: AssignOp,
        value: Expr,
        span: Span,
    },
    GlobalModify {
        name: String,
        value: Expr,
        span: Span,
    },
    TypeAlias {
        name: String,
        ty: TypeExpr,
        exported: bool,
    },
    Interface {
        name: String,
        free: bool,
        fields: Vec<(String, TypeExpr)>,
        exported: bool,
    },
    Blueprint {
        name: String,
        parent: Option<BlueprintParent>,
        fields: Vec<BlueprintField>,
        methods: Vec<BlueprintMethod>,
    },
    DataBlueprint {
        name: String,
        parent: Option<BlueprintParent>,
        fields: Vec<DataBlueprintField>,
    },
    Enum {
        name: String,
        variants: Vec<EnumVariant>,
    },
    For {
        binders: ForBinders,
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
    Match {
        first: bool,
        scrutinees: Vec<Expr>,
        arms: Vec<MatchArm>,
        default_body: Option<Vec<Stmt>>,
    },
    Try {
        body: Vec<Stmt>,
        /// `None` when `catch` is omitted (errors are swallowed).
        catch: Option<TryCatch>,
    },
    Break,
    Continue,
    Return {
        value: Option<Expr>,
        span: Span,
    },
    Throw(Expr),
    Func {
        name: String,
        params: Vec<Param>,
        return_type: Option<TypeExpr>,
        body: Vec<Stmt>,
        exported: bool,
        is_async: bool,
        span: Span,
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
