use crate::error::{Result, VantaError};
use crate::token::{StringPart, Token, TokenKind};

pub struct Lexer {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    column: usize,
}

impl Lexer {
    pub fn new(source: &str) -> Self {
        Self {
            chars: source.chars().collect(),
            pos: 0,
            line: 1,
            column: 1,
        }
    }

    pub fn tokenize(mut self) -> Result<Vec<Token>> {
        let mut tokens = Vec::new();

        loop {
            match self.next_token()? {
                Some(token) => {
                    let is_eof = matches!(token.kind, TokenKind::Eof);
                    tokens.push(token);
                    if is_eof {
                        break;
                    }
                }
                None => continue, // skipped comment
            }
        }

        Ok(tokens)
    }

    /// Returns the next token, or `None` when a line comment was skipped.
    fn next_token(&mut self) -> Result<Option<Token>> {
        self.skip_whitespace_except_newline();

        let line = self.line;
        let column = self.column;

        let Some(ch) = self.peek() else {
            return Ok(Some(Token::new(TokenKind::Eof, line, column)));
        };

        let token = match ch {
            '\n' => {
                self.advance();
                Token::new(TokenKind::Newline, line, column)
            }
            '(' => {
                self.advance();
                Token::new(TokenKind::LeftParen, line, column)
            }
            ')' => {
                self.advance();
                Token::new(TokenKind::RightParen, line, column)
            }
            '{' => {
                self.advance();
                Token::new(TokenKind::LeftBrace, line, column)
            }
            '}' => {
                self.advance();
                Token::new(TokenKind::RightBrace, line, column)
            }
            '[' => {
                self.advance();
                Token::new(TokenKind::LeftBracket, line, column)
            }
            ']' => {
                self.advance();
                Token::new(TokenKind::RightBracket, line, column)
            }
            ',' => {
                self.advance();
                Token::new(TokenKind::Comma, line, column)
            }
            ':' => {
                self.advance();
                Token::new(TokenKind::Colon, line, column)
            }
            ';' => {
                self.advance();
                Token::new(TokenKind::Semicolon, line, column)
            }
            '.' => {
                self.advance();
                if self.peek() == Some('.') && self.peek_at(1) == Some('.') {
                    self.advance();
                    self.advance();
                    Token::new(TokenKind::Ellipsis, line, column)
                } else {
                    Token::new(TokenKind::Dot, line, column)
                }
            }
            '=' => {
                self.advance();
                if self.peek() == Some('=') {
                    self.advance();
                    Token::new(TokenKind::EqualEqual, line, column)
                } else if self.peek() == Some('>') {
                    self.advance();
                    Token::new(TokenKind::FatArrow, line, column)
                } else {
                    Token::new(TokenKind::Equal, line, column)
                }
            }
            '!' => {
                self.advance();
                if self.peek() == Some('=') {
                    self.advance();
                    Token::new(TokenKind::BangEqual, line, column)
                } else {
                    Token::new(TokenKind::Bang, line, column)
                }
            }
            '&' => {
                self.advance();
                if self.peek() == Some('&') {
                    self.advance();
                    Token::new(TokenKind::AmpAmp, line, column)
                } else {
                    return Err(VantaError::new(
                        "unexpected character `&` (did you mean `&&`?)",
                        line,
                        column,
                    ));
                }
            }
            '|' => {
                self.advance();
                if self.peek() == Some('|') {
                    self.advance();
                    Token::new(TokenKind::PipePipe, line, column)
                } else {
                    Token::new(TokenKind::Pipe, line, column)
                }
            }
            '>' => {
                self.advance();
                if self.peek() == Some('=') {
                    self.advance();
                    Token::new(TokenKind::GreaterEqual, line, column)
                } else {
                    Token::new(TokenKind::Greater, line, column)
                }
            }
            '<' => {
                self.advance();
                if self.peek() == Some('=') {
                    self.advance();
                    Token::new(TokenKind::LessEqual, line, column)
                } else {
                    Token::new(TokenKind::Less, line, column)
                }
            }
            '?' => {
                self.advance();
                if self.peek() == Some('?') {
                    self.advance();
                    Token::new(TokenKind::QuestionQuestion, line, column)
                } else {
                    Token::new(TokenKind::Question, line, column)
                }
            }
            '+' => {
                self.advance();
                if self.peek() == Some('=') {
                    self.advance();
                    Token::new(TokenKind::PlusEqual, line, column)
                } else {
                    Token::new(TokenKind::Plus, line, column)
                }
            }
            '%' => {
                self.advance();
                Token::new(TokenKind::Percent, line, column)
            }
            '*' => {
                self.advance();
                if self.peek() == Some('*') {
                    self.advance();
                    Token::new(TokenKind::StarStar, line, column)
                } else if self.peek() == Some('=') {
                    self.advance();
                    Token::new(TokenKind::StarEqual, line, column)
                } else {
                    Token::new(TokenKind::Star, line, column)
                }
            }
            '/' => {
                self.advance();
                if self.peek() == Some('/') {
                    self.advance();
                    Token::new(TokenKind::SlashSlash, line, column)
                } else if self.peek() == Some('=') {
                    self.advance();
                    Token::new(TokenKind::SlashEqual, line, column)
                } else {
                    Token::new(TokenKind::Slash, line, column)
                }
            }
            '-' => {
                self.advance();
                if self.peek() == Some('>') {
                    self.advance();
                    Token::new(TokenKind::Arrow, line, column)
                } else if self.peek() == Some('=') {
                    self.advance();
                    Token::new(TokenKind::MinusEqual, line, column)
                } else {
                    Token::new(TokenKind::Minus, line, column)
                }
            }
            '"' => self.string_literal(line, column, false)?,
            '#' => {
                self.skip_line_comment();
                return Ok(None);
            }
            c if c.is_ascii_digit() => self.number(line, column)?,
            c if is_ident_start(c) => {
                // Python-style f-strings: `f"..."` / `F"..."`.
                if matches!(c, 'f' | 'F') && self.peek_at(1) == Some('"') {
                    self.advance(); // consume `f` / `F`
                    self.string_literal(line, column, true)?
                } else {
                    self.identifier(line, column)
                }
            }
            c => {
                return Err(VantaError::new(
                    format!("unexpected character `{c}`"),
                    line,
                    column,
                ));
            }
        };

        Ok(Some(token))
    }

    fn number(&mut self, line: usize, column: usize) -> Result<Token> {
        let mut raw = String::new();
        let mut is_float = false;

        // Hex literals: `0x` / `0X` + hex digits → int (useful for GUI colors).
        if self.peek() == Some('0') && matches!(self.peek_at(1), Some('x') | Some('X')) {
            raw.push(self.advance().unwrap()); // '0'
            raw.push(self.advance().unwrap()); // 'x' / 'X'
            let mut has_digit = false;
            while let Some(ch) = self.peek() {
                if ch.is_ascii_hexdigit() {
                    has_digit = true;
                    raw.push(ch);
                    self.advance();
                } else {
                    break;
                }
            }
            if !has_digit {
                return Err(VantaError::new(
                    format!("invalid hex number `{raw}`"),
                    line,
                    column,
                ));
            }
            let value = i64::from_str_radix(&raw[2..], 16).map_err(|_| {
                VantaError::new(format!("invalid hex number `{raw}`"), line, column)
            })?;
            return Ok(Token::new(TokenKind::Number(value), line, column));
        }

        while let Some(ch) = self.peek() {
            if ch.is_ascii_digit() {
                raw.push(ch);
                self.advance();
            } else {
                break;
            }
        }

        // Fraction: require at least one digit after `.` so `1.` stays int + Dot.
        if self.peek() == Some('.') {
            if let Some(next) = self.peek_at(1) {
                if next.is_ascii_digit() {
                    is_float = true;
                    raw.push('.');
                    self.advance(); // '.'
                    while let Some(ch) = self.peek() {
                        if ch.is_ascii_digit() {
                            raw.push(ch);
                            self.advance();
                        } else {
                            break;
                        }
                    }
                }
            }
        }

        // Scientific notation: `e` / `E` + optional sign + digits.
        if matches!(self.peek(), Some('e') | Some('E')) {
            let exp_start = raw.len();
            let e = self.peek().unwrap();
            raw.push(e);
            self.advance();
            if matches!(self.peek(), Some('+') | Some('-')) {
                raw.push(self.peek().unwrap());
                self.advance();
            }
            let mut has_exp_digit = false;
            while let Some(ch) = self.peek() {
                if ch.is_ascii_digit() {
                    has_exp_digit = true;
                    raw.push(ch);
                    self.advance();
                } else {
                    break;
                }
            }
            if !has_exp_digit {
                return Err(VantaError::new(
                    format!("invalid number `{}`", &raw[..=exp_start]),
                    line,
                    column,
                ));
            }
            is_float = true;
        }

        if is_float {
            let value = raw.parse::<f64>().map_err(|_| {
                VantaError::new(format!("invalid number `{raw}`"), line, column)
            })?;
            Ok(Token::new(TokenKind::Float(value), line, column))
        } else {
            let value = raw.parse::<i64>().map_err(|_| {
                VantaError::new(format!("invalid number `{raw}`"), line, column)
            })?;
            Ok(Token::new(TokenKind::Number(value), line, column))
        }
    }

    fn peek_at(&self, offset: usize) -> Option<char> {
        self.chars.get(self.pos + offset).copied()
    }

    fn string_literal(
        &mut self,
        line: usize,
        column: usize,
        interpolate: bool,
    ) -> Result<Token> {
        self.advance(); // opening "
        let mut parts: Vec<StringPart> = Vec::new();
        let mut text = String::new();
        let mut has_expr = false;

        while let Some(ch) = self.peek() {
            if ch == '"' {
                self.advance();
                if !has_expr {
                    return Ok(Token::new(TokenKind::String(text), line, column));
                }
                parts.push(StringPart::Text(std::mem::take(&mut text)));
                return Ok(Token::new(
                    TokenKind::InterpolatedString(parts),
                    line,
                    column,
                ));
            }
            if ch == '\n' {
                return Err(VantaError::new(
                    "unterminated string literal",
                    line,
                    column,
                ));
            }
            if ch == '\\' {
                self.advance();
                let Some(escaped) = self.peek() else {
                    return Err(VantaError::new(
                        "unterminated string literal",
                        line,
                        column,
                    ));
                };
                let mapped = match escaped {
                    'n' => '\n',
                    't' => '\t',
                    'r' => '\r',
                    '"' => '"',
                    '\\' => '\\',
                    other => {
                        return Err(VantaError::new(
                            format!("unknown escape sequence `\\{other}`"),
                            self.line,
                            self.column,
                        ));
                    }
                };
                text.push(mapped);
                self.advance();
                continue;
            }
            if interpolate && ch == '{' {
                if self.peek_at(1) == Some('{') {
                    self.advance();
                    self.advance();
                    text.push('{');
                    continue;
                }
                parts.push(StringPart::Text(std::mem::take(&mut text)));
                has_expr = true;
                self.advance(); // opening `{` of the hole
                let expr_tokens = self.tokenize_interpolation_expr(line, column)?;
                parts.push(StringPart::Expr(expr_tokens));
                continue;
            }
            if interpolate && ch == '}' {
                if self.peek_at(1) == Some('}') {
                    self.advance();
                    self.advance();
                    text.push('}');
                    continue;
                }
                return Err(VantaError::new(
                    "unmatched `}` in f-string",
                    self.line,
                    self.column,
                ));
            }
            text.push(ch);
            self.advance();
        }

        Err(VantaError::new(
            "unterminated string literal",
            line,
            column,
        ))
    }

    /// Tokenize the expression inside `{...}` until the matching closing `}`.
    fn tokenize_interpolation_expr(
        &mut self,
        string_line: usize,
        string_column: usize,
    ) -> Result<Vec<Token>> {
        let mut tokens = Vec::new();
        let mut depth: usize = 0;

        // Allow newlines as whitespace inside interpolation holes.
        self.skip_whitespace_and_newlines();
        if self.peek() == Some('}') {
            return Err(VantaError::new(
                "empty interpolation expression",
                self.line,
                self.column,
            ));
        }

        loop {
            self.skip_whitespace_and_newlines();

            let line = self.line;
            let column = self.column;

            let Some(ch) = self.peek() else {
                return Err(VantaError::new(
                    "unclosed `{` in string interpolation",
                    string_line,
                    string_column,
                ));
            };

            if ch == '}' && depth == 0 {
                self.advance(); // closing `}` of the hole
                tokens.push(Token::new(TokenKind::Eof, line, column));
                return Ok(tokens);
            }

            let Some(token) = self.next_token()? else {
                continue; // skipped comment
            };

            if matches!(token.kind, TokenKind::Eof) {
                return Err(VantaError::new(
                    "unclosed `{` in string interpolation",
                    string_line,
                    string_column,
                ));
            }

            match &token.kind {
                TokenKind::LeftBrace => depth += 1,
                TokenKind::RightBrace => {
                    if depth == 0 {
                        // Should have been handled by the peek check above.
                        return Err(VantaError::new(
                            "unclosed `{` in string interpolation",
                            string_line,
                            string_column,
                        ));
                    }
                    depth -= 1;
                }
                TokenKind::Newline => {
                    // Treat as whitespace inside holes; do not emit.
                    continue;
                }
                _ => {}
            }

            tokens.push(token);
        }
    }

    fn skip_whitespace_and_newlines(&mut self) {
        while let Some(ch) = self.peek() {
            if ch == ' ' || ch == '\t' || ch == '\r' || ch == '\n' {
                self.advance();
            } else if ch == '#' {
                self.skip_line_comment();
            } else {
                break;
            }
        }
    }

    fn identifier(&mut self, line: usize, column: usize) -> Token {
        let mut name = String::new();
        while let Some(ch) = self.peek() {
            if is_ident_continue(ch) {
                name.push(ch);
                self.advance();
            } else {
                break;
            }
        }
        let kind = match name.as_str() {
            "func" => TokenKind::Func,
            "async" => TokenKind::Async,
            "await" => TokenKind::Await,
            "var" => TokenKind::Var,
            "const" => TokenKind::Const,
            "global" => TokenKind::Global,
            "modify" => TokenKind::Modify,
            "for" => TokenKind::For,
            "in" => TokenKind::In,
            "while" => TokenKind::While,
            "iterate" => TokenKind::Iterate,
            "if" => TokenKind::If,
            "elif" => TokenKind::Elif,
            "else" => TokenKind::Else,
            "break" => TokenKind::Break,
            "continue" => TokenKind::Continue,
            "return" => TokenKind::Return,
            "import" => TokenKind::Import,
            "export" => TokenKind::Export,
            "from" => TokenKind::From,
            "as" => TokenKind::As,
            "like" => TokenKind::Like,
            "builtin" => TokenKind::Builtin,
            "interface" => TokenKind::Interface,
            "free" => TokenKind::Free,
            "blueprint" => TokenKind::Blueprint,
            "data" => TokenKind::Data,
            "public" => TokenKind::Public,
            "private" => TokenKind::Private,
            "super" => TokenKind::Super,
            "and" => TokenKind::And,
            "or" => TokenKind::Or,
            "not" => TokenKind::Not,
            "match" => TokenKind::Match,
            "case" => TokenKind::Case,
            "default" => TokenKind::Default,
            "try" => TokenKind::Try,
            "catch" => TokenKind::Catch,
            "throw" => TokenKind::Throw,
            "magic" => TokenKind::Magic,
            "True" => TokenKind::Bool(true),
            "False" => TokenKind::Bool(false),
            "null" => TokenKind::Null,
            _ => TokenKind::Identifier(name),
        };
        Token::new(kind, line, column)
    }

    fn skip_whitespace_except_newline(&mut self) {
        while let Some(ch) = self.peek() {
            if ch == ' ' || ch == '\t' || ch == '\r' {
                self.advance();
            } else {
                break;
            }
        }
    }

    fn skip_line_comment(&mut self) {
        while let Some(ch) = self.peek() {
            if ch == '\n' {
                break;
            }
            self.advance();
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn advance(&mut self) -> Option<char> {
        let ch = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        if ch == '\n' {
            self.line += 1;
            self.column = 1;
        } else {
            self.column += 1;
        }
        Some(ch)
    }
}

fn is_ident_start(ch: char) -> bool {
    ch.is_ascii_alphabetic() || ch == '_'
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizes_array_and_for() {
        let tokens = Lexer::new("for i, item in list { }").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::For);
        assert_eq!(tokens[1].kind, TokenKind::Identifier("i".to_string()));
        assert_eq!(tokens[2].kind, TokenKind::Comma);
        assert_eq!(tokens[3].kind, TokenKind::Identifier("item".to_string()));
        assert_eq!(tokens[4].kind, TokenKind::In);
    }

    #[test]
    fn tokenizes_try_catch() {
        let tokens = Lexer::new("try { } catch(error) { }").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Try);
        assert_eq!(tokens[3].kind, TokenKind::Catch);
        assert_eq!(tokens[4].kind, TokenKind::LeftParen);
        assert_eq!(tokens[5].kind, TokenKind::Identifier("error".to_string()));
        assert_eq!(tokens[6].kind, TokenKind::RightParen);
    }

    #[test]
    fn tokenizes_throw() {
        let tokens = Lexer::new(r#"throw "boom""#).tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Throw);
        assert_eq!(tokens[1].kind, TokenKind::String("boom".into()));
    }

    #[test]
    fn tokenizes_number_and_brackets() {
        let tokens = Lexer::new("[1, 2]").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::LeftBracket);
        assert_eq!(tokens[1].kind, TokenKind::Number(1));
        assert_eq!(tokens[2].kind, TokenKind::Comma);
        assert_eq!(tokens[3].kind, TokenKind::Number(2));
        assert_eq!(tokens[4].kind, TokenKind::RightBracket);
    }

    #[test]
    fn tokenizes_import_export_and_dot() {
        let tokens = Lexer::new(r#"import * from "m" as m"#)
            .tokenize()
            .unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Import);
        assert_eq!(tokens[1].kind, TokenKind::Star);
        assert_eq!(tokens[2].kind, TokenKind::From);
        assert_eq!(tokens[3].kind, TokenKind::String("m".into()));
        assert_eq!(tokens[4].kind, TokenKind::As);

        let tokens = Lexer::new("10 like string").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Number(10));
        assert_eq!(tokens[1].kind, TokenKind::Like);
        assert_eq!(tokens[2].kind, TokenKind::Identifier("string".into()));

        let tokens = Lexer::new("export *:func").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Export);
        assert_eq!(tokens[1].kind, TokenKind::Star);
        assert_eq!(tokens[2].kind, TokenKind::Colon);
        assert_eq!(tokens[3].kind, TokenKind::Func);

        let tokens = Lexer::new("a.b").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Identifier("a".into()));
        assert_eq!(tokens[1].kind, TokenKind::Dot);
        assert_eq!(tokens[2].kind, TokenKind::Identifier("b".into()));

        let tokens = Lexer::new("...xs").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Ellipsis);
        assert_eq!(tokens[1].kind, TokenKind::Identifier("xs".into()));
        assert_eq!(tokens[2].kind, TokenKind::Eof);

        let tokens = Lexer::new("a..b").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Identifier("a".into()));
        assert_eq!(tokens[1].kind, TokenKind::Dot);
        assert_eq!(tokens[2].kind, TokenKind::Dot);
        assert_eq!(tokens[3].kind, TokenKind::Identifier("b".into()));
    }

    #[test]
    fn tokenizes_async_await() {
        let tokens = Lexer::new("async func f() { await x }")
            .tokenize()
            .unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Async);
        assert_eq!(tokens[1].kind, TokenKind::Func);
        assert!(matches!(tokens[2].kind, TokenKind::Identifier(_)));
        assert_eq!(tokens[6].kind, TokenKind::Await);
    }

    #[test]
    fn tokenizes_logical_operators() {
        let tokens = Lexer::new("and or not && || !").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::And);
        assert_eq!(tokens[1].kind, TokenKind::Or);
        assert_eq!(tokens[2].kind, TokenKind::Not);
        assert_eq!(tokens[3].kind, TokenKind::AmpAmp);
        assert_eq!(tokens[4].kind, TokenKind::PipePipe);
        assert_eq!(tokens[5].kind, TokenKind::Bang);
        assert_eq!(tokens[6].kind, TokenKind::Eof);

        let tokens = Lexer::new("!=").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::BangEqual);

        let tokens = Lexer::new("string | null").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Identifier("string".into()));
        assert_eq!(tokens[1].kind, TokenKind::Pipe);
        assert_eq!(tokens[2].kind, TokenKind::Null);
    }

    #[test]
    fn tokenizes_float_literals() {
        let tokens = Lexer::new("3.14").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Float(3.14));
        assert_eq!(tokens[1].kind, TokenKind::Eof);

        let tokens = Lexer::new("1e3").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Float(1000.0));

        let tokens = Lexer::new("2.5e-2").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Float(0.025));

        // Trailing dot stays int + Dot (member access), not a float.
        let tokens = Lexer::new("1.field").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Number(1));
        assert_eq!(tokens[1].kind, TokenKind::Dot);
        assert_eq!(tokens[2].kind, TokenKind::Identifier("field".into()));
    }

    #[test]
    fn tokenizes_plain_string_without_holes() {
        let tokens = Lexer::new(r#""hello""#).tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::String("hello".into()));
    }

    #[test]
    fn plain_string_keeps_braces_literal() {
        let tokens = Lexer::new(r#""Hello, {name}!""#).tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::String("Hello, {name}!".into()));
    }

    #[test]
    fn tokenizes_fstring_brace_escapes() {
        let tokens = Lexer::new(r#"f"a{{b}}c""#).tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::String("a{b}c".into()));
    }

    #[test]
    fn tokenizes_interpolated_fstring() {
        let tokens = Lexer::new(r#"f"Hello, {name}!""#).tokenize().unwrap();
        match &tokens[0].kind {
            TokenKind::InterpolatedString(parts) => {
                assert_eq!(parts.len(), 3);
                assert_eq!(parts[0], StringPart::Text("Hello, ".into()));
                match &parts[1] {
                    StringPart::Expr(expr_tokens) => {
                        assert_eq!(expr_tokens[0].kind, TokenKind::Identifier("name".into()));
                        assert_eq!(expr_tokens.last().unwrap().kind, TokenKind::Eof);
                    }
                    other => panic!("expected expr part, got {other:?}"),
                }
                assert_eq!(parts[2], StringPart::Text("!".into()));
            }
            other => panic!("expected interpolated string, got {other:?}"),
        }
    }

    #[test]
    fn f_identifier_still_works() {
        let tokens = Lexer::new("f + 1").tokenize().unwrap();
        assert_eq!(tokens[0].kind, TokenKind::Identifier("f".into()));
        assert_eq!(tokens[1].kind, TokenKind::Plus);
    }

    #[test]
    fn rejects_unclosed_interpolation() {
        let err = Lexer::new("f\"hi {name").tokenize().unwrap_err();
        assert!(
            err.message.contains("unclosed `{`") || err.message.contains("unterminated string"),
            "unexpected error: {}",
            err.message
        );
    }

    #[test]
    fn rejects_empty_interpolation() {
        let err = Lexer::new(r#"f"hi {}""#).tokenize().unwrap_err();
        assert!(err.message.contains("empty interpolation"));
    }

    #[test]
    fn rejects_unmatched_closing_brace_in_fstring() {
        let err = Lexer::new(r#"f"hi }""#).tokenize().unwrap_err();
        assert!(err.message.contains("unmatched `}`"));
    }
}
