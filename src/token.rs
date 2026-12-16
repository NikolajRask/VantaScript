#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    // Keywords
    Func,
    Var,
    Const,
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

    // Literals & names
    Identifier(String),
    String(String),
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
    Question,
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
