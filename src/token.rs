#[derive(Debug, Clone, PartialEq)]
pub enum StringPart {
    Text(String),
    Expr(Vec<Token>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Keywords
    Func,
    Async,
    Await,
    Var,
    Const,
    Global,
    Modify,
    For,
    In,
    While,
    Iterate,
    If,
    Elif,
    Else,
    Break,
    Continue,
    Return,
    Import,
    Export,
    From,
    As,
    Like,
    Builtin,
    Interface,
    Free,
    Blueprint,
    Data,
    Public,
    Private,
    Super,
    And,
    Or,
    Not,
    Match,
    Case,
    Default,
    Try,
    Catch,
    Throw,
    Magic,

    // Literals & names
    Identifier(String),
    String(String),
    /// `f"..."` string with at least one `{expr}` hole.
    InterpolatedString(Vec<StringPart>),
    Number(i64),
    Float(f64),
    Bool(bool),
    Null,

    // Punctuation
    LeftParen,
    RightParen,
    LeftBrace,
    RightBrace,
    LeftBracket,
    RightBracket,
    Comma,
    Colon,
    Semicolon,
    Dot,
    /// `...` spread / rest ellipsis.
    Ellipsis,
    Question,
    QuestionQuestion,
    Arrow,
    FatArrow,
    Newline,
    Eof,

    // Operators
    Equal,
    EqualEqual,
    BangEqual,
    Bang,
    Greater,
    GreaterEqual,
    Less,
    LessEqual,
    Plus,
    PlusEqual,
    Minus,
    MinusEqual,
    Star,
    StarStar,
    StarEqual,
    Slash,
    SlashSlash,
    SlashEqual,
    Percent,
    AmpAmp,
    Pipe,
    PipePipe,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
    pub column: usize,
}

impl Token {
    pub fn new(kind: TokenKind, line: usize, column: usize) -> Self {
        Self { kind, line, column }
    }
}
