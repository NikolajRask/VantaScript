use crate::ast::{
    ArrayElem, AssignOp, AssignTarget, BinaryOp, BindingPattern, BlueprintField, BlueprintMethod,
    BlueprintParent, CasePattern, DataBlueprintField, EnumVariant, ExportStarKind, Expr, ForBinders,
    ImportKind, InterpPart, MatchArm, ObjectField, Param, Program, Span, Stmt, TryCatch, TypeExpr,
    Visibility,
};
use crate::error::{Result, VantaError};
use crate::token::{StringPart, Token, TokenKind};

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, pos: 0 }
    }

    pub fn parse(mut self) -> Result<Program> {
        let mut statements = Vec::new();

        while !self.is_at_end() {
            self.skip_newlines();
            if self.is_at_end() {
                break;
            }
            statements.push(self.parse_statement()?);
            self.skip_newlines();
        }

        Ok(Program { statements })
    }

    fn parse_statement(&mut self) -> Result<Stmt> {
        if self.check(&TokenKind::Export) {
            return self.parse_export();
        }
        if self.check(&TokenKind::Import) {
            return self.parse_import();
        }
        if self.check(&TokenKind::Builtin) {
            return self.parse_builtin_decl();
        }
        if self.check(&TokenKind::Interface) {
            return self.parse_interface(false);
        }
        if self.check(&TokenKind::Data) {
            return self.parse_data_blueprint();
        }
        if self.check(&TokenKind::Blueprint) {
            return self.parse_blueprint();
        }
        if self.check(&TokenKind::Magic) {
            return self.parse_magic();
        }
        if self.check(&TokenKind::Async) {
            self.advance();
            self.skip_newlines();
            if !self.check(&TokenKind::Func) {
                let tok = self.peek();
                return Err(VantaError::new(
                    "expected `func` after `async`",
                    tok.line,
                    tok.column,
                ));
            }
            return self.parse_func(false, true);
        }
        if self.check(&TokenKind::Func) {
            return self.parse_func(false, false);
        }
        if self.check(&TokenKind::Global) {
            return self.parse_global();
        }
        if self.check(&TokenKind::Var) || self.check(&TokenKind::Const) {
            return self.parse_binding(false, false);
        }
        if self.check(&TokenKind::For) {
            return self.parse_for();
        }
        if self.check(&TokenKind::While) {
            return self.parse_while();
        }
        if self.check(&TokenKind::If) {
            return self.parse_if();
        }
        if self.check(&TokenKind::Match) {
            return self.parse_match();
        }
        if self.check(&TokenKind::Try) {
            return self.parse_try();
        }
        if self.check(&TokenKind::Break) {
            self.advance();
            return Ok(Stmt::Break);
        }
        if self.check(&TokenKind::Continue) {
            self.advance();
            return Ok(Stmt::Continue);
        }
        if self.check(&TokenKind::Return) {
            return self.parse_return();
        }
        if self.check(&TokenKind::Throw) {
            return self.parse_throw();
        }
        if self.is_assignment_start() {
            return self.parse_assign();
        }
        if self.is_type_alias_start() {
            return self.parse_type_alias(false);
        }
        if self.is_enum_start() {
            return self.parse_enum();
        }
        if self.is_read_statement_start() {
            return self.parse_read();
        }
        let expr = self.parse_expression()?;
        Ok(Stmt::Expr(expr))
    }

    fn is_type_alias_start(&self) -> bool {
        matches!(&self.peek().kind, TokenKind::Identifier(name) if name == "type")
            && matches!(self.peek_at(1).kind, TokenKind::Identifier(_))
            && matches!(self.peek_at(2).kind, TokenKind::Equal)
    }

    /// Contextual `enum` (Identifier), so `enum` can still be used as a name elsewhere.
    fn is_enum_start(&self) -> bool {
        matches!(&self.peek().kind, TokenKind::Identifier(name) if name == "enum")
            && matches!(self.peek_at(1).kind, TokenKind::Identifier(_))
    }

    fn is_read_statement_start(&self) -> bool {
        matches!(&self.peek().kind, TokenKind::Identifier(name) if name == "read")
            && matches!(self.peek_at(1).kind, TokenKind::String(_))
    }

    fn parse_type_alias(&mut self, exported: bool) -> Result<Stmt> {
        // Contextual `type` keyword (Identifier), so `type()` builtin still works.
        self.advance();
        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected type alias name",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();
        self.expect(&TokenKind::Equal)?;
        self.skip_newlines();
        let ty = self.parse_type()?;
        Ok(Stmt::TypeAlias {
            name,
            ty,
            exported,
        })
    }

    fn parse_enum(&mut self) -> Result<Stmt> {
        // Contextual `enum` keyword (Identifier).
        let enum_tok = self.advance().clone();
        self.skip_newlines();

        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected enum name after `enum`",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();
        self.skip_newlines();

        self.expect(&TokenKind::Equal).map_err(|_| {
            VantaError::new(
                format!("expected `=` after enum name `{name}`"),
                name_tok.line,
                name_tok.column,
            )
        })?;
        self.skip_newlines();

        self.expect(&TokenKind::LeftBrace).map_err(|_| {
            VantaError::new(
                "expected `{` to start enum body",
                enum_tok.line,
                enum_tok.column,
            )
        })?;

        let mut variants = Vec::new();
        let mut seen = std::collections::HashSet::new();
        loop {
            self.skip_newlines();
            if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                break;
            }

            let variant_tok = self.peek().clone();
            let TokenKind::Identifier(variant_name) = &variant_tok.kind else {
                return Err(VantaError::new(
                    "expected variant name in enum body",
                    variant_tok.line,
                    variant_tok.column,
                ));
            };
            let variant_name = variant_name.clone();
            if !seen.insert(variant_name.clone()) {
                return Err(VantaError::new(
                    format!("duplicate enum variant `{variant_name}`"),
                    variant_tok.line,
                    variant_tok.column,
                ));
            }
            self.advance();
            self.skip_newlines();

            let value = if self.check(&TokenKind::Equal) {
                self.advance();
                self.skip_newlines();
                Some(self.parse_enum_variant_value(&variant_name)?)
            } else {
                None
            };

            variants.push(EnumVariant {
                name: variant_name,
                value,
            });

            self.skip_newlines();
            if self.check(&TokenKind::Comma) {
                self.advance();
            }
        }

        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close enum body",
                enum_tok.line,
                enum_tok.column,
            )
        })?;

        Ok(Stmt::Enum { name, variants })
    }

    fn parse_enum_variant_value(&mut self, variant_name: &str) -> Result<Expr> {
        let tok = self.peek().clone();
        match &tok.kind {
            TokenKind::String(s) => {
                self.advance();
                Ok(Expr::String(s.clone()))
            }
            TokenKind::Number(n) => {
                self.advance();
                Ok(Expr::Number(*n))
            }
            TokenKind::Float(f) => {
                self.advance();
                Ok(Expr::Float(*f))
            }
            TokenKind::Bool(b) => {
                self.advance();
                Ok(Expr::Bool(*b))
            }
            TokenKind::Null => {
                self.advance();
                Ok(Expr::Null)
            }
            _ => Err(VantaError::new(
                format!(
                    "enum variant `{variant_name}` value must be a string, number, bool, or null literal"
                ),
                tok.line,
                tok.column,
            )),
        }
    }

    fn parse_read(&mut self) -> Result<Stmt> {
        let read_tok = self.advance().clone();
        self.skip_newlines();

        let path_tok = self.peek().clone();
        let TokenKind::String(path) = &path_tok.kind else {
            return Err(VantaError::new(
                "expected string path after `read`",
                path_tok.line,
                path_tok.column,
            ));
        };
        let path = path.clone();
        self.advance();

        self.skip_newlines();
        self.expect(&TokenKind::As).map_err(|_| {
            VantaError::new(
                "expected `as` after path in `read` statement",
                read_tok.line,
                read_tok.column,
            )
        })?;
        self.skip_newlines();

        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected variable name after `as`",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();

        Ok(Stmt::Read { path, name })
    }

    fn parse_export(&mut self) -> Result<Stmt> {
        let export_tok = self.advance().clone();
        self.skip_newlines();

        if self.check(&TokenKind::Star) {
            self.advance();
            self.skip_newlines();
            if self.check(&TokenKind::Colon) {
                self.advance();
                self.skip_newlines();
                if self.check(&TokenKind::Func) {
                    self.advance();
                    return Ok(Stmt::ExportStar(ExportStarKind::Funcs));
                }
                if self.check(&TokenKind::Var) {
                    self.advance();
                    return Ok(Stmt::ExportStar(ExportStarKind::Vars));
                }
                if self.check(&TokenKind::Interface) {
                    self.advance();
                    return Ok(Stmt::ExportStar(ExportStarKind::Interfaces));
                }
                if matches!(&self.peek().kind, TokenKind::Identifier(name) if name == "type") {
                    self.advance();
                    return Ok(Stmt::ExportStar(ExportStarKind::Types));
                }
                let tok = self.peek();
                return Err(VantaError::new(
                    "expected `func`, `var`, `interface`, or `type` after `export *:`",
                    tok.line,
                    tok.column,
                ));
            }
            return Ok(Stmt::ExportStar(ExportStarKind::All));
        }

        if self.check(&TokenKind::Async) {
            self.advance();
            self.skip_newlines();
            if !self.check(&TokenKind::Func) {
                let tok = self.peek();
                return Err(VantaError::new(
                    "expected `func` after `async`",
                    tok.line,
                    tok.column,
                ));
            }
            return self.parse_func(true, true);
        }
        if self.check(&TokenKind::Func) {
            return self.parse_func(true, false);
        }
        if self.check(&TokenKind::Var) || self.check(&TokenKind::Const) {
            return self.parse_binding(true, false);
        }
        if self.check(&TokenKind::Interface) {
            return self.parse_interface(true);
        }
        if self.is_type_alias_start() {
            return self.parse_type_alias(true);
        }

        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected `*`, `func`, `var`, `const`, `interface`, `type`, or name after `export`",
                export_tok.line,
                export_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();
        Ok(Stmt::ExportName(name))
    }

    fn parse_import(&mut self) -> Result<Stmt> {
        let import_tok = self.advance().clone();
        self.skip_newlines();

        let kind = if self.check(&TokenKind::Star) {
            self.advance();
            ImportKind::Star
        } else {
            let name_tok = self.peek().clone();
            let TokenKind::Identifier(name) = &name_tok.kind else {
                return Err(VantaError::new(
                    "expected `*` or name after `import`",
                    name_tok.line,
                    name_tok.column,
                ));
            };
            let name = name.clone();
            self.advance();

            // `import i:Name` / `import t:Name` — typed imports.
            if (name == "i" || name == "t") && self.check(&TokenKind::Colon) {
                self.advance();
                self.skip_newlines();
                let type_tok = self.peek().clone();
                let TokenKind::Identifier(type_name) = &type_tok.kind else {
                    return Err(VantaError::new(
                        if name == "i" {
                            "expected interface name after `import i:`"
                        } else {
                            "expected type alias name after `import t:`"
                        },
                        type_tok.line,
                        type_tok.column,
                    ));
                };
                let type_name = type_name.clone();
                self.advance();
                if name == "i" {
                    ImportKind::Interface(type_name)
                } else {
                    ImportKind::TypeAlias(type_name)
                }
            } else {
                ImportKind::Named(name)
            }
        };

        self.skip_newlines();
        self.expect(&TokenKind::From).map_err(|_| {
            VantaError::new("expected `from` in import", import_tok.line, import_tok.column)
        })?;
        self.skip_newlines();

        let path_tok = self.peek().clone();
        let TokenKind::String(path) = &path_tok.kind else {
            return Err(VantaError::new(
                "expected string path after `from`",
                path_tok.line,
                path_tok.column,
            ));
        };
        let path = path.clone();
        self.advance();

        self.skip_newlines();
        // `import name from "path"` (no `as`) loads the whole module as `name`.
        // `import name from "path" as alias` imports the named export.
        // `import * from "path" as alias` always requires `as`.
        // `import i:Name` / `import t:Name` bind locally as Name unless `as` is given.
        let (kind, alias) = if self.check(&TokenKind::As) {
            self.advance();
            self.skip_newlines();
            let alias_tok = self.peek().clone();
            let TokenKind::Identifier(alias) = &alias_tok.kind else {
                return Err(VantaError::new(
                    "expected alias name after `as`",
                    alias_tok.line,
                    alias_tok.column,
                ));
            };
            let alias = alias.clone();
            self.advance();
            (kind, alias)
        } else {
            match kind {
                ImportKind::Star => {
                    return Err(VantaError::new(
                        "expected `as` after `import * from \"...\"`",
                        import_tok.line,
                        import_tok.column,
                    ));
                }
                ImportKind::Named(name) => (ImportKind::Star, name),
                ImportKind::Interface(name) => {
                    let local = name.clone();
                    (ImportKind::Interface(name), local)
                }
                ImportKind::TypeAlias(name) => {
                    let local = name.clone();
                    (ImportKind::TypeAlias(name), local)
                }
            }
        };

        Ok(Stmt::Import { kind, path, alias })
    }

    fn parse_return(&mut self) -> Result<Stmt> {
        let return_tok = self.advance().clone(); // return
        let span = Span::from_token_len(return_tok.line, return_tok.column, "return".len());
        if self.can_start_expression() {
            let value = self.parse_expression()?;
            Ok(Stmt::Return {
                value: Some(value),
                span,
            })
        } else {
            Ok(Stmt::Return {
                value: None,
                span,
            })
        }
    }

    fn parse_throw(&mut self) -> Result<Stmt> {
        let throw_tok = self.advance().clone();
        if !self.can_start_expression() {
            return Err(VantaError::new(
                "expected expression after `throw`",
                throw_tok.line,
                throw_tok.column,
            ));
        }
        let value = self.parse_expression()?;
        Ok(Stmt::Throw(value))
    }

    fn can_start_expression(&self) -> bool {
        matches!(
            self.peek().kind,
            TokenKind::String(_)
                | TokenKind::InterpolatedString(_)
                | TokenKind::Number(_)
                | TokenKind::Float(_)
                | TokenKind::Bool(_)
                | TokenKind::Null
                | TokenKind::Identifier(_)
                | TokenKind::LeftParen
                | TokenKind::LeftBracket
                | TokenKind::LeftBrace
                | TokenKind::Minus
                | TokenKind::Not
                | TokenKind::Bang
                | TokenKind::Await
                | TokenKind::Async
        )
    }

    fn is_assignment_start(&self) -> bool {
        if !matches!(self.peek().kind, TokenKind::Identifier(_)) {
            return false;
        }
        let mut i = 1;
        let mut saw_suffix = false;
        loop {
            match &self.peek_at(i).kind {
                TokenKind::Dot => {
                    i += 1;
                    if !matches!(self.peek_at(i).kind, TokenKind::Identifier(_)) {
                        return false;
                    }
                    i += 1;
                    saw_suffix = true;
                }
                TokenKind::LeftBracket => {
                    i += 1;
                    // Skip a balanced `[ … ]` index expression (may contain nested brackets).
                    let mut depth = 1;
                    while depth > 0 {
                        match &self.peek_at(i).kind {
                            TokenKind::Eof => return false,
                            TokenKind::LeftBracket => {
                                depth += 1;
                                i += 1;
                            }
                            TokenKind::RightBracket => {
                                depth -= 1;
                                i += 1;
                            }
                            _ => i += 1,
                        }
                    }
                    saw_suffix = true;
                }
                TokenKind::Equal
                | TokenKind::PlusEqual
                | TokenKind::MinusEqual
                | TokenKind::StarEqual
                | TokenKind::SlashEqual => return true,
                // `map { … }` is a literal, not an assignment start.
                TokenKind::LeftBrace if !saw_suffix => return false,
                _ => return false,
            }
        }
    }

    fn parse_global(&mut self) -> Result<Stmt> {
        self.advance();
        self.skip_newlines();

        if self.check(&TokenKind::Var) || self.check(&TokenKind::Const) {
            return self.parse_binding(false, true);
        }
        if self.check(&TokenKind::Modify) {
            return self.parse_global_modify();
        }

        let tok = self.peek();
        Err(VantaError::new(
            "expected `var`, `const`, or `modify` after `global`",
            tok.line,
            tok.column,
        ))
    }

    fn parse_global_modify(&mut self) -> Result<Stmt> {
        let modify_tok = self.advance().clone();
        self.skip_newlines();

        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected variable name after `global modify`",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();

        self.skip_newlines();
        self.expect(&TokenKind::Equal).map_err(|_| {
            VantaError::new(
                "expected `=` in `global modify`",
                modify_tok.line,
                modify_tok.column,
            )
        })?;
        self.skip_newlines();

        let value = self.parse_expression()?;
        let span = Span::from_token_len(name_tok.line, name_tok.column, name.len());
        Ok(Stmt::GlobalModify { name, value, span })
    }

    fn parse_binding(&mut self, exported: bool, global: bool) -> Result<Stmt> {
        let keyword = self.advance().clone();
        let mutable = matches!(keyword.kind, TokenKind::Var);
        let keyword_name = if mutable { "var" } else { "const" };
        self.skip_newlines();

        let start = self.peek().clone();
        let pattern = self.parse_binding_pattern().map_err(|err| {
            if err.message.starts_with("expected") {
                VantaError::new(
                    format!("expected variable name or pattern after `{keyword_name}`"),
                    start.line,
                    start.column,
                )
            } else {
                err
            }
        })?;

        let mut type_annotation = None;
        // Type annotations only on simple `var name: T = …` bindings.
        if matches!(pattern, BindingPattern::Name(_)) && self.check(&TokenKind::Colon) {
            self.advance();
            self.skip_newlines();
            type_annotation = Some(self.parse_type()?);
        }

        self.skip_newlines();
        self.expect(&TokenKind::Equal).map_err(|_| {
            VantaError::new(
                format!("expected `=` in `{keyword_name}` declaration"),
                keyword.line,
                keyword.column,
            )
        })?;
        self.skip_newlines();

        let initializer = self.parse_expression()?;
        let span = Span::at(start.line, start.column);
        Ok(Stmt::Var {
            pattern,
            mutable,
            type_annotation,
            initializer,
            exported,
            global,
            span,
        })
    }

    fn parse_binding_pattern(&mut self) -> Result<BindingPattern> {
        let tok = self.peek().clone();
        match &tok.kind {
            TokenKind::Identifier(name) => {
                let name = name.clone();
                self.advance();
                Ok(BindingPattern::Name(name))
            }
            TokenKind::LeftParen => self.parse_binding_tuple_pattern(false),
            TokenKind::LeftBracket => self.parse_binding_tuple_pattern(true),
            TokenKind::LeftBrace => self.parse_binding_object_pattern(),
            _ => Err(VantaError::new(
                "expected binding pattern",
                tok.line,
                tok.column,
            )),
        }
    }

    fn parse_binding_tuple_pattern(&mut self, brackets: bool) -> Result<BindingPattern> {
        let open = self.advance().clone();
        let (open_ch, close_kind, close_ch) = if brackets {
            ('[', TokenKind::RightBracket, ']')
        } else {
            ('(', TokenKind::RightParen, ')')
        };
        self.skip_newlines();
        let mut elements = Vec::new();
        if !self.check(&close_kind) {
            loop {
                self.skip_newlines();
                elements.push(self.parse_binding_pattern()?);
                self.skip_newlines();
                if self.check(&TokenKind::Comma) {
                    self.advance();
                    self.skip_newlines();
                    if self.check(&close_kind) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        self.expect(&close_kind).map_err(|_| {
            VantaError::new(
                format!("expected `{close_ch}` to close `{open_ch}…{close_ch}` binding pattern"),
                open.line,
                open.column,
            )
        })?;
        Ok(BindingPattern::Tuple(elements))
    }

    fn parse_binding_object_pattern(&mut self) -> Result<BindingPattern> {
        let brace = self.advance().clone();
        self.skip_newlines();
        let mut fields = Vec::new();
        if !self.check(&TokenKind::RightBrace) {
            loop {
                self.skip_newlines();
                let key_tok = self.peek().clone();
                let TokenKind::Identifier(field) = &key_tok.kind else {
                    return Err(VantaError::new(
                        "expected field name in object binding pattern",
                        key_tok.line,
                        key_tok.column,
                    ));
                };
                let field = field.clone();
                self.advance();
                self.skip_newlines();
                let pattern = if self.check(&TokenKind::Colon) {
                    self.advance();
                    self.skip_newlines();
                    self.parse_binding_pattern()?
                } else {
                    BindingPattern::Name(field.clone())
                };
                fields.push((field, pattern));
                self.skip_newlines();
                if self.check(&TokenKind::Comma) {
                    self.advance();
                    self.skip_newlines();
                    if self.check(&TokenKind::RightBrace) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close object binding pattern",
                brace.line,
                brace.column,
            )
        })?;
        Ok(BindingPattern::Object(fields))
    }

    fn parse_type(&mut self) -> Result<TypeExpr> {
        let ty = self.parse_type_postfix()?;
        if !self.check(&TokenKind::Pipe) {
            return Ok(ty);
        }
        let mut parts = vec![ty];
        while self.check(&TokenKind::Pipe) {
            self.advance();
            self.skip_newlines();
            parts.push(self.parse_type_postfix()?);
        }
        Ok(TypeExpr::Union(parts))
    }

    fn parse_type_postfix(&mut self) -> Result<TypeExpr> {
        let mut ty = self.parse_type_primary()?;
        while self.check(&TokenKind::LeftBracket) {
            self.advance();
            self.expect(&TokenKind::RightBracket)?;
            ty = TypeExpr::Array(Box::new(ty));
        }
        Ok(ty)
    }

    fn parse_type_primary(&mut self) -> Result<TypeExpr> {
        if self.check(&TokenKind::LeftParen) {
            return self.parse_paren_or_tuple_type();
        }
        let type_tok = self.peek().clone();
        let type_name = match &type_tok.kind {
            TokenKind::Identifier(name) => name.clone(),
            // `null` is a keyword literal, but also a valid type name.
            TokenKind::Null => "null".to_string(),
            _ => {
                return Err(VantaError::new(
                    "expected type name",
                    type_tok.line,
                    type_tok.column,
                ));
            }
        };
        self.advance();

        // `map[K, V]` — not array sugar (`map[]`).
        if type_name == "map" && self.check(&TokenKind::LeftBracket) {
            let bracket = self.advance().clone();
            self.skip_newlines();
            let key = self.parse_type()?;
            self.skip_newlines();
            self.expect(&TokenKind::Comma).map_err(|_| {
                VantaError::new(
                    "expected `,` in `map[K, V]` type",
                    bracket.line,
                    bracket.column,
                )
            })?;
            self.skip_newlines();
            let value = self.parse_type()?;
            self.skip_newlines();
            self.expect(&TokenKind::RightBracket).map_err(|_| {
                VantaError::new(
                    "expected `]` to close `map[K, V]` type",
                    bracket.line,
                    bracket.column,
                )
            })?;
            return Ok(TypeExpr::Map {
                key: Box::new(key),
                value: Box::new(value),
            });
        }

        Ok(TypeExpr::Named(type_name))
    }

    fn parse_paren_or_tuple_type(&mut self) -> Result<TypeExpr> {
        self.expect(&TokenKind::LeftParen)?;
        self.skip_newlines();

        if self.check(&TokenKind::RightParen) {
            self.advance();
            return Ok(TypeExpr::Tuple(vec![]));
        }

        let first = self.parse_type()?;
        self.skip_newlines();

        if self.check(&TokenKind::Comma) {
            let mut parts = vec![first];
            while self.check(&TokenKind::Comma) {
                self.advance();
                self.skip_newlines();
                if self.check(&TokenKind::RightParen) {
                    break;
                }
                parts.push(self.parse_type()?);
                self.skip_newlines();
            }
            self.expect(&TokenKind::RightParen)?;
            return Ok(TypeExpr::Tuple(parts));
        }

        self.expect(&TokenKind::RightParen)?;
        Ok(first)
    }

    fn parse_for(&mut self) -> Result<Stmt> {
        let for_tok = self.advance().clone();
        self.skip_newlines();

        let binders = if matches!(
            self.peek().kind,
            TokenKind::LeftParen | TokenKind::LeftBracket | TokenKind::LeftBrace
        ) {
            ForBinders::Destructure(self.parse_binding_pattern()?)
        } else {
            let first_tok = self.peek().clone();
            let TokenKind::Identifier(first_name) = &first_tok.kind else {
                return Err(VantaError::new(
                    "expected name or pattern after `for`",
                    first_tok.line,
                    first_tok.column,
                ));
            };
            let first_name = first_name.clone();
            self.advance();
            self.skip_newlines();

            if self.check(&TokenKind::Comma) {
                self.advance();
                self.skip_newlines();
                let item_tok = self.peek().clone();
                let TokenKind::Identifier(item_name) = &item_tok.kind else {
                    return Err(VantaError::new(
                        "expected item name in `for` loop",
                        item_tok.line,
                        item_tok.column,
                    ));
                };
                let item_name = item_name.clone();
                self.advance();
                ForBinders::IndexItem {
                    index: first_name,
                    item: item_name,
                }
            } else {
                ForBinders::Item(first_name)
            }
        };

        self.skip_newlines();
        self.expect(&TokenKind::In).map_err(|_| {
            VantaError::new("expected `in` in `for` loop", for_tok.line, for_tok.column)
        })?;
        self.skip_newlines();

        let iterable = self.parse_expression()?;
        self.skip_newlines();
        self.expect(&TokenKind::LeftBrace).map_err(|_| {
            VantaError::new(
                "expected `{` to start `for` body",
                for_tok.line,
                for_tok.column,
            )
        })?;

        let mut body = Vec::new();
        loop {
            self.skip_newlines();
            if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                break;
            }
            body.push(self.parse_statement()?);
        }

        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close `for` body",
                for_tok.line,
                for_tok.column,
            )
        })?;

        Ok(Stmt::For {
            binders,
            iterable,
            body,
        })
    }

    fn parse_builtin_decl(&mut self) -> Result<Stmt> {
        let builtin_tok = self.advance().clone();
        self.skip_newlines();

        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected builtin name after `builtin`",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();

        self.expect(&TokenKind::LeftParen).map_err(|_| {
            VantaError::new(
                "expected `(` after builtin name",
                builtin_tok.line,
                builtin_tok.column,
            )
        })?;
        let params = self.parse_params()?;
        self.expect(&TokenKind::RightParen)?;
        self.skip_newlines();

        let mut return_type = None;
        if self.check(&TokenKind::Arrow) {
            self.advance();
            self.skip_newlines();
            return_type = Some(self.parse_type()?);
        }

        Ok(Stmt::BuiltinDecl {
            name,
            params,
            return_type,
        })
    }

    fn parse_while(&mut self) -> Result<Stmt> {
        let while_tok = self.advance().clone();
        self.skip_newlines();

        let condition = self.parse_expression()?;
        self.skip_newlines();

        let mut index_name = None;
        if self.check(&TokenKind::Iterate) {
            self.advance();
            self.skip_newlines();
            let index_tok = self.peek().clone();
            let TokenKind::Identifier(name) = &index_tok.kind else {
                return Err(VantaError::new(
                    "expected index name after `iterate`",
                    index_tok.line,
                    index_tok.column,
                ));
            };
            index_name = Some(name.clone());
            self.advance();
            self.skip_newlines();
        }

        self.expect(&TokenKind::LeftBrace).map_err(|_| {
            VantaError::new(
                "expected `{` to start `while` body",
                while_tok.line,
                while_tok.column,
            )
        })?;

        let mut body = Vec::new();
        loop {
            self.skip_newlines();
            if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                break;
            }
            body.push(self.parse_statement()?);
        }

        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close `while` body",
                while_tok.line,
                while_tok.column,
            )
        })?;

        Ok(Stmt::While {
            condition,
            index_name,
            body,
        })
    }

    fn parse_if(&mut self) -> Result<Stmt> {
        let if_tok = self.advance().clone();
        self.skip_newlines();

        let condition = self.parse_expression()?;
        self.skip_newlines();
        let (then_body, colon_style) = self.parse_block_body("if", &if_tok)?;

        let mut elifs = Vec::new();
        loop {
            self.skip_newlines();
            if !self.check(&TokenKind::Elif) {
                break;
            }
            // Colon-style `elif` must line up with the matching `if`.
            if colon_style && self.peek().column != if_tok.column {
                break;
            }
            let elif_tok = self.advance().clone();
            self.skip_newlines();
            let elif_cond = self.parse_expression()?;
            self.skip_newlines();
            let (elif_body, _) = self.parse_block_body("elif", &elif_tok)?;
            elifs.push((elif_cond, elif_body));
        }

        self.skip_newlines();
        let else_body = if self.check(&TokenKind::Else)
            && (!colon_style || self.peek().column == if_tok.column)
        {
            let else_tok = self.advance().clone();
            self.skip_newlines();
            let (body, _) = self.parse_block_body("else", &else_tok)?;
            Some(body)
        } else {
            None
        };

        Ok(Stmt::If {
            condition,
            then_body,
            elifs,
            else_body,
        })
    }

    fn parse_try(&mut self) -> Result<Stmt> {
        let try_tok = self.advance().clone();
        self.skip_newlines();
        let (body, colon_style) = self.parse_block_body("try", &try_tok)?;

        self.skip_newlines();
        let catch = if self.check(&TokenKind::Catch)
            && (!colon_style || self.peek().column == try_tok.column)
        {
            let catch_tok = self.advance().clone();
            self.skip_newlines();

            let name = if self.check(&TokenKind::LeftParen) {
                self.advance();
                self.skip_newlines();
                let name_tok = self.advance().clone();
                let TokenKind::Identifier(name) = &name_tok.kind else {
                    return Err(VantaError::new(
                        "expected identifier in `catch(...)`",
                        name_tok.line,
                        name_tok.column,
                    ));
                };
                let name = name.clone();
                self.skip_newlines();
                self.expect(&TokenKind::RightParen).map_err(|_| {
                    VantaError::new(
                        "expected `)` after catch binding",
                        catch_tok.line,
                        catch_tok.column,
                    )
                })?;
                self.skip_newlines();
                Some(name)
            } else {
                None
            };

            let (catch_body, _) = self.parse_block_body("catch", &catch_tok)?;
            Some(TryCatch {
                name,
                body: catch_body,
            })
        } else {
            None
        };

        Ok(Stmt::Try { body, catch })
    }

    fn parse_block_body(&mut self, keyword: &str, keyword_tok: &Token) -> Result<(Vec<Stmt>, bool)> {
        if self.check(&TokenKind::LeftBrace) {
            Ok((
                self.parse_brace_block(keyword, keyword_tok.line, keyword_tok.column)?,
                false,
            ))
        } else if self.check(&TokenKind::Colon) {
            Ok((self.parse_colon_suite(keyword, keyword_tok)?, true))
        } else {
            Err(VantaError::new(
                format!("expected `{{` or `:` to start `{keyword}` body"),
                keyword_tok.line,
                keyword_tok.column,
            ))
        }
    }

    fn parse_colon_suite(&mut self, keyword: &str, keyword_tok: &Token) -> Result<Vec<Stmt>> {
        let colon = self.advance().clone();
        self.skip_newlines();

        if self.is_at_end() {
            return Err(VantaError::new(
                format!("expected body after `{keyword}:`"),
                colon.line,
                colon.column,
            ));
        }

        let first = self.peek();
        if first.column <= keyword_tok.column {
            return Err(VantaError::new(
                format!("expected indented body after `{keyword}:`"),
                colon.line,
                colon.column,
            ));
        }

        let body_column = first.column;
        let mut body = Vec::new();
        loop {
            self.skip_newlines();
            if self.is_at_end() {
                break;
            }
            let tok = self.peek();
            if tok.column < body_column {
                break;
            }
            if tok.column > body_column {
                return Err(VantaError::new(
                    "unexpected indent",
                    tok.line,
                    tok.column,
                ));
            }
            body.push(self.parse_statement()?);
        }
        Ok(body)
    }

    fn parse_brace_block(
        &mut self,
        keyword: &str,
        line: usize,
        column: usize,
    ) -> Result<Vec<Stmt>> {
        self.expect(&TokenKind::LeftBrace).map_err(|_| {
            VantaError::new(
                format!("expected `{{` to start `{keyword}` body"),
                line,
                column,
            )
        })?;

        let mut body = Vec::new();
        loop {
            self.skip_newlines();
            if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                break;
            }
            body.push(self.parse_statement()?);
        }

        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                format!("expected `}}` to close `{keyword}` body"),
                line,
                column,
            )
        })?;
        Ok(body)
    }

    fn parse_match(&mut self) -> Result<Stmt> {
        let match_tok = self.advance().clone();
        self.skip_newlines();

        let first = if matches!(&self.peek().kind, TokenKind::Identifier(name) if name == "first") {
            self.advance();
            self.skip_newlines();
            true
        } else {
            false
        };

        let mut scrutinees = Vec::new();
        loop {
            scrutinees.push(self.parse_expression()?);
            self.skip_newlines();
            if !self.check(&TokenKind::Comma) {
                break;
            }
            self.advance();
            self.skip_newlines();
        }

        if scrutinees.is_empty() {
            return Err(VantaError::new(
                "expected at least one value after `match`",
                match_tok.line,
                match_tok.column,
            ));
        }

        self.skip_newlines();
        self.expect(&TokenKind::LeftBrace).map_err(|_| {
            VantaError::new(
                "expected `{` to start `match` body",
                match_tok.line,
                match_tok.column,
            )
        })?;

        let mut arms = Vec::new();
        let mut default_body = None;

        loop {
            self.skip_newlines();
            if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                break;
            }
            if self.check(&TokenKind::Default) {
                let default_tok = self.advance().clone();
                self.skip_newlines();
                default_body = Some(self.parse_brace_block(
                    "default",
                    default_tok.line,
                    default_tok.column,
                )?);
                self.skip_newlines();
                break;
            }
            if !self.check(&TokenKind::Case) {
                let tok = self.peek();
                return Err(VantaError::new(
                    "expected `case` or `default` in `match`",
                    tok.line,
                    tok.column,
                ));
            }
            let case_tok = self.advance().clone();
            self.skip_newlines();
            let pattern = self.parse_case_pattern()?;
            self.validate_case_pattern_arity(&pattern, scrutinees.len(), &case_tok)?;
            self.skip_newlines();
            let body = self.parse_brace_block("case", case_tok.line, case_tok.column)?;
            arms.push(MatchArm { pattern, body });
        }

        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close `match` body",
                match_tok.line,
                match_tok.column,
            )
        })?;

        Ok(Stmt::Match {
            first,
            scrutinees,
            arms,
            default_body,
        })
    }

    fn validate_case_pattern_arity(
        &self,
        pattern: &CasePattern,
        arity: usize,
        case_tok: &Token,
    ) -> Result<()> {
        match pattern {
            CasePattern::Sum(_) | CasePattern::Multiply(_) => Ok(()),
            CasePattern::Tuple { elements, soft } => {
                if elements.len() != arity {
                    return Err(VantaError::new(
                        format!(
                            "`case` pattern has {} slot(s), but `match` has {arity} value(s)",
                            elements.len()
                        ),
                        case_tok.line,
                        case_tok.column,
                    ));
                }
                if *soft && !elements.iter().any(pattern_is_concrete) {
                    return Err(VantaError::new(
                        "soft `case` tuple needs at least one concrete pattern",
                        case_tok.line,
                        case_tok.column,
                    ));
                }
                Ok(())
            }
            CasePattern::Value(_)
            | CasePattern::Wildcard
            | CasePattern::Capture(_)
            | CasePattern::Object { .. } => {
                if arity != 1 {
                    return Err(VantaError::new(
                        format!(
                            "`case` pattern has 1 slot, but `match` has {arity} value(s); use a tuple pattern"
                        ),
                        case_tok.line,
                        case_tok.column,
                    ));
                }
                Ok(())
            }
        }
    }

    fn parse_case_pattern(&mut self) -> Result<CasePattern> {
        if self.check(&TokenKind::Question) {
            self.advance();
            if let TokenKind::Identifier(name) = &self.peek().kind {
                let name = name.clone();
                self.advance();
                return Ok(CasePattern::Capture(name));
            }
            return Ok(CasePattern::Wildcard);
        }

        if let TokenKind::Identifier(name) = &self.peek().kind {
            if name == "sum" || name == "multiply" {
                let kind = name.clone();
                let start = self.peek().clone();
                // Only treat as aggregate pattern when followed by `(`.
                if matches!(self.peek_at(1).kind, TokenKind::LeftParen) {
                    self.advance(); // sum / multiply
                    self.expect(&TokenKind::LeftParen).map_err(|_| {
                        VantaError::new(
                            format!("expected `(` after `{kind}`"),
                            start.line,
                            start.column,
                        )
                    })?;
                    self.skip_newlines();
                    let expr = self.parse_expression()?;
                    self.skip_newlines();
                    self.expect(&TokenKind::RightParen).map_err(|_| {
                        VantaError::new(
                            format!("expected `)` after `{kind}(...)`"),
                            start.line,
                            start.column,
                        )
                    })?;
                    return Ok(if kind == "sum" {
                        CasePattern::Sum(expr)
                    } else {
                        CasePattern::Multiply(expr)
                    });
                }
            }
        }

        if self.check(&TokenKind::LeftParen) {
            return self.parse_tuple_pattern();
        }

        if self.check(&TokenKind::LeftBrace) {
            return self.parse_object_case_pattern();
        }

        let expr = self.parse_expression()?;
        Ok(CasePattern::Value(expr))
    }

    fn parse_object_case_pattern(&mut self) -> Result<CasePattern> {
        let brace = self.advance().clone();
        self.skip_newlines();
        let mut fields = Vec::new();
        if !self.check(&TokenKind::RightBrace) {
            loop {
                self.skip_newlines();
                let key_tok = self.peek().clone();
                let TokenKind::Identifier(field) = &key_tok.kind else {
                    return Err(VantaError::new(
                        "expected field name in object `case` pattern",
                        key_tok.line,
                        key_tok.column,
                    ));
                };
                let field = field.clone();
                self.advance();
                self.skip_newlines();
                let pattern = if self.check(&TokenKind::Colon) {
                    self.advance();
                    self.skip_newlines();
                    self.parse_case_pattern()?
                } else {
                    // Shorthand `{ name }` → capture as `name`.
                    CasePattern::Capture(field.clone())
                };
                fields.push((field, pattern));
                self.skip_newlines();
                if self.check(&TokenKind::Comma) {
                    self.advance();
                    self.skip_newlines();
                    if self.check(&TokenKind::RightBrace) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close object `case` pattern",
                brace.line,
                brace.column,
            )
        })?;
        Ok(CasePattern::Object { fields })
    }

    fn parse_tuple_pattern(&mut self) -> Result<CasePattern> {
        let open = self.advance().clone(); // (
        self.skip_newlines();

        let mut elements = Vec::new();
        if !self.check(&TokenKind::RightParen) {
            loop {
                elements.push(self.parse_case_pattern()?);
                self.skip_newlines();
                if !self.check(&TokenKind::Comma) {
                    break;
                }
                self.advance();
                self.skip_newlines();
                if self.check(&TokenKind::RightParen) {
                    break;
                }
            }
        }

        self.expect(&TokenKind::RightParen).map_err(|_| {
            VantaError::new(
                "expected `)` to close `case` tuple pattern",
                open.line,
                open.column,
            )
        })?;

        let soft = if self.check(&TokenKind::Question) {
            self.advance();
            true
        } else {
            false
        };

        Ok(CasePattern::Tuple { elements, soft })
    }

    fn parse_assign(&mut self) -> Result<Stmt> {
        let name_tok = self.advance().clone();
        let TokenKind::Identifier(root) = name_tok.kind else {
            unreachable!("assignment start requires identifier");
        };
        let span = Span::from_token_len(name_tok.line, name_tok.column, root.len().max(1));

        // Build a chain of `.field` / `[index]`, then peel the last step into AssignTarget.
        enum Suffix {
            Member(String),
            Index(Expr),
        }
        let mut object = Expr::Identifier(root.clone());
        let mut pending: Option<Suffix> = None;

        loop {
            if self.check(&TokenKind::Dot) {
                self.advance();
                let field_tok = self.peek().clone();
                let TokenKind::Identifier(name) = &field_tok.kind else {
                    return Err(VantaError::new(
                        "expected field name after `.`",
                        field_tok.line,
                        field_tok.column,
                    ));
                };
                let name = name.clone();
                self.advance();
                if let Some(prev) = pending.take() {
                    object = match prev {
                        Suffix::Member(field) => Expr::Member {
                            object: Box::new(object),
                            field,
                        },
                        Suffix::Index(index) => Expr::Index {
                            object: Box::new(object),
                            index: Box::new(index),
                        },
                    };
                }
                pending = Some(Suffix::Member(name));
            } else if self.check(&TokenKind::LeftBracket) {
                self.advance();
                self.skip_newlines();
                let index = self.parse_expression()?;
                self.skip_newlines();
                self.expect(&TokenKind::RightBracket)?;
                if let Some(prev) = pending.take() {
                    object = match prev {
                        Suffix::Member(field) => Expr::Member {
                            object: Box::new(object),
                            field,
                        },
                        Suffix::Index(prev_index) => Expr::Index {
                            object: Box::new(object),
                            index: Box::new(prev_index),
                        },
                    };
                }
                pending = Some(Suffix::Index(index));
            } else {
                break;
            }
        }

        let target = match pending {
            Some(Suffix::Member(field)) => AssignTarget::Member { object, field },
            Some(Suffix::Index(index)) => AssignTarget::Index { object, index },
            None => AssignTarget::Name(root),
        };

        let op = match &self.peek().kind {
            TokenKind::Equal => AssignOp::Assign,
            TokenKind::PlusEqual => AssignOp::Add,
            TokenKind::MinusEqual => AssignOp::Sub,
            TokenKind::StarEqual => AssignOp::Mul,
            TokenKind::SlashEqual => AssignOp::Div,
            other => {
                return Err(VantaError::new(
                    format!("expected assignment operator, found {other:?}"),
                    self.peek().line,
                    self.peek().column,
                ));
            }
        };
        self.advance();
        self.skip_newlines();
        let value = self.parse_expression()?;
        Ok(Stmt::Assign {
            target,
            op,
            value,
            span,
        })
    }

    fn parse_interface(&mut self, exported: bool) -> Result<Stmt> {
        let iface_tok = self.advance().clone();
        self.skip_newlines();

        let free = if self.check(&TokenKind::Free) {
            self.advance();
            self.skip_newlines();
            true
        } else {
            false
        };

        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected interface name after `interface`",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();
        self.skip_newlines();

        self.expect(&TokenKind::LeftBrace).map_err(|_| {
            VantaError::new(
                "expected `{` to start interface body",
                iface_tok.line,
                iface_tok.column,
            )
        })?;

        let mut fields = Vec::new();
        let mut seen = std::collections::HashSet::new();
        loop {
            self.skip_newlines();
            if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                break;
            }

            let field_tok = self.peek().clone();
            let TokenKind::Identifier(field_name) = &field_tok.kind else {
                return Err(VantaError::new(
                    "expected field name in interface body",
                    field_tok.line,
                    field_tok.column,
                ));
            };
            let field_name = field_name.clone();
            if !seen.insert(field_name.clone()) {
                return Err(VantaError::new(
                    format!("duplicate interface field `{field_name}`"),
                    field_tok.line,
                    field_tok.column,
                ));
            }
            self.advance();
            self.skip_newlines();

            self.expect(&TokenKind::Colon).map_err(|_| {
                VantaError::new(
                    format!("expected `:` after interface field `{field_name}`"),
                    field_tok.line,
                    field_tok.column,
                )
            })?;
            self.skip_newlines();
            let ty = self.parse_type()?;
            self.skip_newlines();
            if self.check(&TokenKind::Semicolon) {
                self.advance();
            }
            fields.push((field_name, ty));
        }

        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close interface body",
                iface_tok.line,
                iface_tok.column,
            )
        })?;

        Ok(Stmt::Interface {
            name,
            free,
            fields,
            exported,
        })
    }

    fn parse_data_blueprint(&mut self) -> Result<Stmt> {
        let data_tok = self.advance().clone();
        self.skip_newlines();
        self.expect(&TokenKind::Blueprint).map_err(|_| {
            VantaError::new(
                "expected `blueprint` after `data`",
                data_tok.line,
                data_tok.column,
            )
        })?;
        self.skip_newlines();

        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected data blueprint name",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();
        self.skip_newlines();

        self.expect(&TokenKind::LeftParen).map_err(|_| {
            VantaError::new(
                "expected `(` after data blueprint name",
                name_tok.line,
                name_tok.column,
            )
        })?;

        let mut fields = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let mut seen_optional = false;
        if !self.check(&TokenKind::RightParen) {
            loop {
                self.skip_newlines();
                let field = self.parse_data_blueprint_field()?;
                if !seen.insert(field.name.clone()) {
                    return Err(VantaError::new(
                        format!("duplicate data blueprint field `{}`", field.name),
                        name_tok.line,
                        name_tok.column,
                    ));
                }
                if field.optional {
                    seen_optional = true;
                } else if seen_optional {
                    return Err(VantaError::new(
                        "required data field cannot follow an optional field",
                        name_tok.line,
                        name_tok.column,
                    ));
                }
                fields.push(field);
                self.skip_newlines();
                if self.check(&TokenKind::Comma) {
                    self.advance();
                    continue;
                }
                break;
            }
        }
        self.expect(&TokenKind::RightParen)?;
        self.skip_newlines();

        let parent = if self.check(&TokenKind::LeftBracket) {
            self.advance();
            self.skip_newlines();
            let parent_tok = self.peek().clone();
            let TokenKind::Identifier(parent_name) = &parent_tok.kind else {
                return Err(VantaError::new(
                    "expected parent data blueprint name after `[`",
                    parent_tok.line,
                    parent_tok.column,
                ));
            };
            let parent_name = parent_name.clone();
            self.advance();
            self.skip_newlines();

            let inherit_private = if self.check(&TokenKind::Colon) {
                self.advance();
                self.skip_newlines();
                self.expect(&TokenKind::Star).map_err(|_| {
                    VantaError::new(
                        "expected `*` after `:` in data blueprint parent (use `Parent:*`)",
                        parent_tok.line,
                        parent_tok.column,
                    )
                })?;
                self.skip_newlines();
                true
            } else {
                false
            };

            self.expect(&TokenKind::RightBracket).map_err(|_| {
                VantaError::new(
                    "expected `]` after parent data blueprint",
                    parent_tok.line,
                    parent_tok.column,
                )
            })?;
            Some(BlueprintParent {
                name: parent_name,
                inherit_private,
            })
        } else {
            None
        };

        if self.check(&TokenKind::LeftBrace) {
            return Err(VantaError::new(
                "data blueprints cannot have a body; use a normal `blueprint` for methods",
                data_tok.line,
                data_tok.column,
            ));
        }

        Ok(Stmt::DataBlueprint {
            name,
            parent,
            fields,
        })
    }

    fn parse_data_blueprint_field(&mut self) -> Result<DataBlueprintField> {
        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected field name in data blueprint",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();

        let optional = if self.check(&TokenKind::Question) {
            self.advance();
            true
        } else {
            false
        };

        self.expect(&TokenKind::Colon).map_err(|_| {
            VantaError::new(
                format!("expected `:` after data field `{name}`"),
                name_tok.line,
                name_tok.column,
            )
        })?;
        self.skip_newlines();
        let type_annotation = self.parse_type()?;
        self.skip_newlines();

        let public = if self.check(&TokenKind::Star) {
            self.advance();
            true
        } else {
            false
        };

        Ok(DataBlueprintField {
            name,
            optional,
            public,
            type_annotation,
        })
    }

    fn parse_blueprint(&mut self) -> Result<Stmt> {
        let bp_tok = self.advance().clone();
        self.skip_newlines();

        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected blueprint name after `blueprint`",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();
        self.skip_newlines();

        let parent = if self.check(&TokenKind::LeftParen) {
            self.advance();
            self.skip_newlines();
            let parent_tok = self.peek().clone();
            let TokenKind::Identifier(parent_name) = &parent_tok.kind else {
                return Err(VantaError::new(
                    "expected parent blueprint name after `(`",
                    parent_tok.line,
                    parent_tok.column,
                ));
            };
            let parent_name = parent_name.clone();
            self.advance();
            self.skip_newlines();

            let inherit_private = if self.check(&TokenKind::Colon) {
                self.advance();
                self.skip_newlines();
                self.expect(&TokenKind::Star).map_err(|_| {
                    VantaError::new(
                        "expected `*` after `:` in blueprint parent (use `Parent:*`)",
                        parent_tok.line,
                        parent_tok.column,
                    )
                })?;
                self.skip_newlines();
                true
            } else {
                false
            };

            self.expect(&TokenKind::RightParen).map_err(|_| {
                VantaError::new(
                    "expected `)` after parent blueprint",
                    parent_tok.line,
                    parent_tok.column,
                )
            })?;
            self.skip_newlines();
            Some(BlueprintParent {
                name: parent_name,
                inherit_private,
            })
        } else {
            None
        };

        self.expect(&TokenKind::LeftBrace).map_err(|_| {
            VantaError::new(
                "expected `{` to start blueprint body",
                bp_tok.line,
                bp_tok.column,
            )
        })?;

        let mut fields = Vec::new();
        let mut methods = Vec::new();
        let mut seen_fields = std::collections::HashSet::new();
        let mut seen_methods = std::collections::HashSet::new();
        let mut has_constructor = false;

        loop {
            self.skip_newlines();
            if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                break;
            }

            let visibility = self.parse_visibility()?;
            self.skip_newlines();

            if self.check(&TokenKind::Var) {
                self.advance();
                self.skip_newlines();
                let field_tok = self.peek().clone();
                let TokenKind::Identifier(field_name) = &field_tok.kind else {
                    return Err(VantaError::new(
                        "expected field name after `var` in blueprint",
                        field_tok.line,
                        field_tok.column,
                    ));
                };
                let field_name = field_name.clone();
                if seen_fields.contains(&field_name) || seen_methods.contains(&field_name) {
                    return Err(VantaError::new(
                        format!("duplicate blueprint member `{field_name}`"),
                        field_tok.line,
                        field_tok.column,
                    ));
                }
                seen_fields.insert(field_name.clone());
                self.advance();
                self.skip_newlines();

                let mut type_annotation = None;
                if self.check(&TokenKind::Colon) {
                    self.advance();
                    self.skip_newlines();
                    type_annotation = Some(self.parse_type()?);
                    self.skip_newlines();
                }

                self.expect(&TokenKind::Equal).map_err(|_| {
                    VantaError::new(
                        format!("expected `=` after blueprint field `{field_name}`"),
                        field_tok.line,
                        field_tok.column,
                    )
                })?;
                self.skip_newlines();
                let initializer = self.parse_expression()?;
                self.skip_newlines();
                if self.check(&TokenKind::Semicolon) {
                    self.advance();
                }

                fields.push(BlueprintField {
                    visibility,
                    name: field_name,
                    type_annotation,
                    initializer,
                });
                continue;
            }

            if self.check(&TokenKind::Func) {
                let func_tok = self.advance().clone();
                self.skip_newlines();
                let method_tok = self.peek().clone();
                let TokenKind::Identifier(method_name) = &method_tok.kind else {
                    return Err(VantaError::new(
                        "expected method name after `func` in blueprint",
                        method_tok.line,
                        method_tok.column,
                    ));
                };
                let method_name = method_name.clone();
                if seen_fields.contains(&method_name) || seen_methods.contains(&method_name) {
                    return Err(VantaError::new(
                        format!("duplicate blueprint member `{method_name}`"),
                        method_tok.line,
                        method_tok.column,
                    ));
                }
                if method_name == "constructor" {
                    if has_constructor {
                        return Err(VantaError::new(
                            "blueprint may only declare one `constructor`",
                            method_tok.line,
                            method_tok.column,
                        ));
                    }
                    has_constructor = true;
                }
                seen_methods.insert(method_name.clone());
                self.advance();

                self.expect(&TokenKind::LeftParen)?;
                let params = self.parse_params()?;
                self.expect(&TokenKind::RightParen)?;
                self.skip_newlines();

                if params
                    .first()
                    .map(|p| p.name.as_str() != "this")
                    .unwrap_or(true)
                {
                    return Err(VantaError::new(
                        format!(
                            "blueprint method `{method_name}` must take `this` as its first parameter"
                        ),
                        method_tok.line,
                        method_tok.column,
                    ));
                }

                let mut return_type = None;
                if self.check(&TokenKind::Arrow) {
                    self.advance();
                    self.skip_newlines();
                    return_type = Some(self.parse_type()?);
                    self.skip_newlines();
                }

                self.expect(&TokenKind::LeftBrace).map_err(|_| {
                    VantaError::new(
                        "expected `{` to start method body",
                        func_tok.line,
                        func_tok.column,
                    )
                })?;

                let mut body = Vec::new();
                loop {
                    self.skip_newlines();
                    if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                        break;
                    }
                    body.push(self.parse_statement()?);
                }

                self.expect(&TokenKind::RightBrace).map_err(|_| {
                    VantaError::new(
                        "expected `}` to close method body",
                        func_tok.line,
                        func_tok.column,
                    )
                })?;

                methods.push(BlueprintMethod {
                    visibility,
                    name: method_name,
                    params,
                    return_type,
                    body,
                });
                continue;
            }

            let bad = self.peek().clone();
            return Err(VantaError::new(
                "expected `var` or `func` after visibility in blueprint body",
                bad.line,
                bad.column,
            ));
        }

        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close blueprint body",
                bp_tok.line,
                bp_tok.column,
            )
        })?;

        if !has_constructor {
            return Err(VantaError::new(
                format!("blueprint `{name}` must declare a `constructor` method"),
                bp_tok.line,
                bp_tok.column,
            ));
        }

        Ok(Stmt::Blueprint {
            name,
            parent,
            fields,
            methods,
        })
    }

    fn parse_visibility(&mut self) -> Result<Visibility> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Public => {
                self.advance();
                Ok(Visibility::Public)
            }
            TokenKind::Private => {
                self.advance();
                Ok(Visibility::Private)
            }
            _ => Err(VantaError::new(
                "expected `public` or `private` before blueprint member",
                tok.line,
                tok.column,
            )),
        }
    }

    fn parse_magic(&mut self) -> Result<Stmt> {
        let magic_tok = self.advance().clone();
        self.skip_newlines();

        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected magic object name after `magic`",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();
        self.skip_newlines();

        self.expect(&TokenKind::LeftBrace).map_err(|_| {
            VantaError::new(
                "expected `{` to start magic object body",
                magic_tok.line,
                magic_tok.column,
            )
        })?;

        let mut fields = Vec::new();
        let mut seen = std::collections::HashSet::new();
        loop {
            self.skip_newlines();
            if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                break;
            }

            let member_magic = self.peek().clone();
            if !matches!(member_magic.kind, TokenKind::Magic) {
                return Err(VantaError::new(
                    "expected `magic func` inside magic object",
                    member_magic.line,
                    member_magic.column,
                ));
            }
            self.advance();
            self.skip_newlines();

            let func_tok = self.peek().clone();
            if !matches!(func_tok.kind, TokenKind::Func) {
                return Err(VantaError::new(
                    "expected `func` after `magic` inside magic object",
                    func_tok.line,
                    func_tok.column,
                ));
            }
            self.advance();
            self.skip_newlines();

            let method_tok = self.peek().clone();
            let TokenKind::Identifier(method_name) = &method_tok.kind else {
                return Err(VantaError::new(
                    "expected function name after `magic func`",
                    method_tok.line,
                    method_tok.column,
                ));
            };
            let method_name = method_name.clone();
            if !seen.insert(method_name.clone()) {
                return Err(VantaError::new(
                    format!("duplicate magic func `{method_name}`"),
                    method_tok.line,
                    method_tok.column,
                ));
            }
            self.advance();

            self.expect(&TokenKind::LeftParen)?;
            let params = self.parse_params()?;
            self.expect(&TokenKind::RightParen)?;
            self.skip_newlines();

            let mut return_type = None;
            if self.check(&TokenKind::Arrow) {
                self.advance();
                self.skip_newlines();
                return_type = Some(self.parse_type()?);
                self.skip_newlines();
            }

            self.expect(&TokenKind::LeftBrace).map_err(|_| {
                VantaError::new(
                    "expected `{` to start magic function body",
                    method_tok.line,
                    method_tok.column,
                )
            })?;

            let mut body = Vec::new();
            loop {
                self.skip_newlines();
                if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                    break;
                }
                body.push(self.parse_statement()?);
            }

            self.expect(&TokenKind::RightBrace).map_err(|_| {
                VantaError::new(
                    "expected `}` to close magic function body",
                    method_tok.line,
                    method_tok.column,
                )
            })?;

            fields.push(ObjectField::Field(
                method_name,
                Expr::Lambda {
                    params,
                    return_type,
                    body,
                    is_async: false,
                },
            ));
        }

        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close magic object body",
                magic_tok.line,
                magic_tok.column,
            )
        })?;

        let span = Span::from_token_len(name_tok.line, name_tok.column, name.len());
        Ok(Stmt::Var {
            pattern: BindingPattern::Name(name),
            mutable: false,
            type_annotation: None,
            initializer: Expr::Object { fields },
            exported: false,
            global: false,
            span,
        })
    }

    fn parse_func(&mut self, exported: bool, is_async: bool) -> Result<Stmt> {
        let func_tok = self.advance().clone();
        self.skip_newlines();

        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected function name after `func`",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();

        self.expect(&TokenKind::LeftParen)?;
        let params = self.parse_params()?;
        self.expect(&TokenKind::RightParen)?;
        self.skip_newlines();

        let mut return_type = None;
        if self.check(&TokenKind::Arrow) {
            self.advance();
            self.skip_newlines();
            return_type = Some(self.parse_type()?);
            self.skip_newlines();
        }

        self.expect(&TokenKind::LeftBrace).map_err(|_| {
            VantaError::new(
                "expected `{` to start function body",
                func_tok.line,
                func_tok.column,
            )
        })?;

        let mut body = Vec::new();
        loop {
            self.skip_newlines();
            if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                break;
            }
            body.push(self.parse_statement()?);
        }

        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close function body",
                func_tok.line,
                func_tok.column,
            )
        })?;

        let span = Span::from_token_len(name_tok.line, name_tok.column, name.len());
        Ok(Stmt::Func {
            name,
            params,
            return_type,
            body,
            exported,
            is_async,
            span,
        })
    }

    fn parse_params(&mut self) -> Result<Vec<Param>> {
        let mut params = Vec::new();
        if self.check(&TokenKind::RightParen) {
            return Ok(params);
        }

        loop {
            self.skip_newlines();
            params.push(self.parse_param()?);
            self.skip_newlines();
            if self.check(&TokenKind::Comma) {
                self.advance();
                continue;
            }
            break;
        }

        let mut seen_optional = false;
        let mut seen_variadic = false;
        for param in &params {
            if seen_variadic {
                return Err(VantaError::new(
                    "variadic parameter must be the last parameter",
                    1,
                    1,
                ));
            }
            if param.variadic {
                seen_variadic = true;
                continue;
            }
            if param.optional {
                seen_optional = true;
            } else if seen_optional {
                return Err(VantaError::new(
                    "required parameter cannot follow an optional parameter",
                    1,
                    1,
                ));
            }
        }

        Ok(params)
    }

    fn parse_param(&mut self) -> Result<Param> {
        let name_tok = self.peek().clone();
        let TokenKind::Identifier(name) = &name_tok.kind else {
            return Err(VantaError::new(
                "expected parameter name",
                name_tok.line,
                name_tok.column,
            ));
        };
        let name = name.clone();
        self.advance();

        let mut optional = false;
        let mut variadic = false;
        if self.check(&TokenKind::Question) {
            self.advance();
            optional = true;
        } else if self.check(&TokenKind::Star) {
            self.advance();
            variadic = true;
        }

        let mut type_annotation = None;
        if self.check(&TokenKind::Colon) {
            self.advance();
            self.skip_newlines();
            type_annotation = Some(self.parse_type()?);
        }

        let mut default = None;
        if self.check(&TokenKind::Equal) {
            if variadic {
                return Err(VantaError::new(
                    "variadic parameter cannot have a default value",
                    name_tok.line,
                    name_tok.column,
                ));
            }
            if optional {
                return Err(VantaError::new(
                    "optional `?` parameter cannot also have a default value (use `name = …` or `name?`)",
                    name_tok.line,
                    name_tok.column,
                ));
            }
            self.advance();
            self.skip_newlines();
            default = Some(self.parse_expression()?);
            optional = true;
        }

        Ok(Param {
            name,
            type_annotation,
            optional,
            variadic,
            default,
        })
    }

    fn parse_expression(&mut self) -> Result<Expr> {
        self.parse_ternary()
    }

    fn parse_ternary(&mut self) -> Result<Expr> {
        let condition = self.parse_nullish()?;
        if !self.check(&TokenKind::Question) {
            return Ok(condition);
        }
        self.advance();
        self.skip_newlines();
        let then_expr = self.parse_expression()?;
        self.skip_newlines();
        let colon_tok = self.peek().clone();
        self.expect(&TokenKind::Colon).map_err(|_| {
            VantaError::new(
                "expected `:` in ternary expression",
                colon_tok.line,
                colon_tok.column,
            )
        })?;
        self.skip_newlines();
        let else_expr = self.parse_ternary()?;
        Ok(Expr::Ternary {
            condition: Box::new(condition),
            then_expr: Box::new(then_expr),
            else_expr: Box::new(else_expr),
        })
    }

    /// `??` — between ternary and `or` / `||` (JS-like: binds tighter than `?:`, looser than `||`).
    fn parse_nullish(&mut self) -> Result<Expr> {
        let mut expr = self.parse_or()?;
        while self.check(&TokenKind::QuestionQuestion) {
            self.advance();
            self.skip_newlines();
            let right = self.parse_or()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op: BinaryOp::NullCoalesce,
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_or(&mut self) -> Result<Expr> {
        let mut expr = self.parse_and()?;
        loop {
            let is_or = match self.peek().kind {
                TokenKind::Or | TokenKind::PipePipe => true,
                _ => false,
            };
            if !is_or {
                break;
            }
            self.advance();
            self.skip_newlines();
            let right = self.parse_and()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op: BinaryOp::Or,
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_and(&mut self) -> Result<Expr> {
        let mut expr = self.parse_comparison()?;
        loop {
            let is_and = match self.peek().kind {
                TokenKind::And | TokenKind::AmpAmp => true,
                _ => false,
            };
            if !is_and {
                break;
            }
            self.advance();
            self.skip_newlines();
            let right = self.parse_comparison()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op: BinaryOp::And,
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_comparison(&mut self) -> Result<Expr> {
        let mut expr = self.parse_additive()?;
        while let Some(op) = self.match_comparison_op() {
            self.skip_newlines();
            let right = self.parse_additive()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op,
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_additive(&mut self) -> Result<Expr> {
        let mut expr = self.parse_multiplicative()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.advance();
            self.skip_newlines();
            let right = self.parse_multiplicative()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op,
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_multiplicative(&mut self) -> Result<Expr> {
        let mut expr = self.parse_power()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::SlashSlash => BinaryOp::FloorDiv,
                TokenKind::Percent => BinaryOp::Mod,
                _ => break,
            };
            self.advance();
            self.skip_newlines();
            let right = self.parse_power()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op,
                right: Box::new(right),
            };
        }
        Ok(expr)
    }

    fn parse_power(&mut self) -> Result<Expr> {
        let base = self.parse_unary()?;
        if self.check(&TokenKind::StarStar) {
            self.advance();
            self.skip_newlines();
            let exponent = self.parse_power()?;
            Ok(Expr::Binary {
                left: Box::new(base),
                op: BinaryOp::Pow,
                right: Box::new(exponent),
            })
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<Expr> {
        if self.check(&TokenKind::Minus) {
            self.advance();
            self.skip_newlines();
            let expr = self.parse_unary()?;
            Ok(Expr::UnaryNeg(Box::new(expr)))
        } else if self.check(&TokenKind::Not) || self.check(&TokenKind::Bang) {
            self.advance();
            self.skip_newlines();
            let expr = self.parse_unary()?;
            Ok(Expr::UnaryNot(Box::new(expr)))
        } else if self.check(&TokenKind::Await) {
            self.advance();
            self.skip_newlines();
            let expr = self.parse_unary()?;
            Ok(Expr::Await(Box::new(expr)))
        } else {
            self.parse_primary()
        }
    }

    fn match_comparison_op(&mut self) -> Option<BinaryOp> {
        let op = match self.peek().kind {
            TokenKind::EqualEqual => BinaryOp::EqualEqual,
            TokenKind::BangEqual => BinaryOp::BangEqual,
            TokenKind::Greater => BinaryOp::Greater,
            TokenKind::GreaterEqual => BinaryOp::GreaterEqual,
            TokenKind::Less => BinaryOp::Less,
            TokenKind::LessEqual => BinaryOp::LessEqual,
            TokenKind::In => BinaryOp::In,
            _ => return None,
        };
        self.advance();
        Some(op)
    }

    fn parse_primary(&mut self) -> Result<Expr> {
        if self.check(&TokenKind::Super) {
            return self.parse_super_call();
        }
        let mut expr = self.parse_atom()?;
        loop {
            if self.check(&TokenKind::LeftBracket) {
                self.advance();
                self.skip_newlines();
                let index = self.parse_expression()?;
                self.skip_newlines();
                self.expect(&TokenKind::RightBracket)?;
                expr = Expr::Index {
                    object: Box::new(expr),
                    index: Box::new(index),
                };
            } else if self.check(&TokenKind::Dot) {
                self.advance();
                self.skip_newlines();
                let field_tok = self.peek().clone();
                let TokenKind::Identifier(field) = &field_tok.kind else {
                    return Err(VantaError::new(
                        "expected field name after `.`",
                        field_tok.line,
                        field_tok.column,
                    ));
                };
                let field = field.clone();
                self.advance();
                expr = Expr::Member {
                    object: Box::new(expr),
                    field,
                };
            } else if self.check(&TokenKind::LeftParen) {
                let line = self.peek().line;
                let column = self.peek().column;
                expr = self.parse_call(expr, line, column)?;
            } else if self.check(&TokenKind::Like) {
                self.advance();
                self.skip_newlines();
                let ty = self.parse_type()?;
                expr = Expr::Like {
                    value: Box::new(expr),
                    ty,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_atom(&mut self) -> Result<Expr> {
        let token = self.peek().clone();
        match &token.kind {
            TokenKind::String(value) => {
                let value = value.clone();
                self.advance();
                Ok(Expr::String(value))
            }
            TokenKind::InterpolatedString(parts) => {
                let parts = parts.clone();
                self.advance();
                let mut out = Vec::with_capacity(parts.len());
                for part in parts {
                    match part {
                        StringPart::Text(text) => out.push(InterpPart::Text(text)),
                        StringPart::Expr(tokens) => {
                            let hole_line = tokens
                                .first()
                                .map(|t| t.line)
                                .unwrap_or(token.line);
                            let hole_column = tokens
                                .first()
                                .map(|t| t.column)
                                .unwrap_or(token.column);
                            let mut sub = Parser::new(tokens);
                            let expr = sub.parse_expression().map_err(|err| {
                                VantaError::new(err.message, hole_line, hole_column)
                            })?;
                            if !matches!(sub.peek().kind, TokenKind::Eof) {
                                return Err(VantaError::new(
                                    "unexpected tokens in string interpolation",
                                    hole_line,
                                    hole_column,
                                ));
                            }
                            out.push(InterpPart::Expr(expr));
                        }
                    }
                }
                Ok(Expr::Interpolated(out))
            }
            TokenKind::Number(value) => {
                let value = *value;
                self.advance();
                Ok(Expr::Number(value))
            }
            TokenKind::Float(value) => {
                let value = *value;
                self.advance();
                Ok(Expr::Float(value))
            }
            TokenKind::Bool(value) => {
                let value = *value;
                self.advance();
                Ok(Expr::Bool(value))
            }
            TokenKind::Null => {
                self.advance();
                Ok(Expr::Null)
            }
            TokenKind::LeftBracket => self.parse_array(),
            TokenKind::LeftBrace => self.parse_object(),
            TokenKind::Async => {
                let async_tok = self.advance().clone();
                self.skip_newlines();
                if self.looks_like_lambda() {
                    self.parse_lambda(true)
                } else {
                    Err(VantaError::new(
                        "expected `(` after `async` for async lambda",
                        async_tok.line,
                        async_tok.column,
                    ))
                }
            }
            TokenKind::LeftParen => {
                if self.looks_like_lambda() {
                    self.parse_lambda(false)
                } else {
                    self.parse_paren_or_tuple()
                }
            }
            TokenKind::Identifier(name) => {
                let name = name.clone();
                // Contextual `map { … }` literal (not a hard keyword).
                if name == "map" && matches!(self.peek_at(1).kind, TokenKind::LeftBrace) {
                    self.advance();
                    return self.parse_map_literal();
                }
                self.advance();
                Ok(Expr::Identifier(name))
            }
            other => Err(VantaError::new(
                format!("expected expression, found {other:?}"),
                token.line,
                token.column,
            )),
        }
    }

    fn parse_map_literal(&mut self) -> Result<Expr> {
        let brace = self.advance().clone();
        let mut entries = Vec::new();
        self.skip_newlines();
        if !self.check(&TokenKind::RightBrace) {
            loop {
                self.skip_newlines();
                let key = self.parse_expression()?;
                self.skip_newlines();
                self.expect(&TokenKind::Colon).map_err(|_| {
                    VantaError::new(
                        "expected `:` after map key",
                        brace.line,
                        brace.column,
                    )
                })?;
                self.skip_newlines();
                let value = self.parse_expression()?;
                entries.push((key, value));
                self.skip_newlines();
                if self.check(&TokenKind::Comma) {
                    self.advance();
                    self.skip_newlines();
                    if self.check(&TokenKind::RightBrace) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close map literal",
                brace.line,
                brace.column,
            )
        })?;
        Ok(Expr::Map { entries })
    }

    fn parse_object(&mut self) -> Result<Expr> {
        let brace = self.advance().clone();
        let mut fields = Vec::new();
        self.skip_newlines();
        if !self.check(&TokenKind::RightBrace) {
            loop {
                self.skip_newlines();
                let key_tok = self.peek().clone();
                if matches!(key_tok.kind, TokenKind::Ellipsis) {
                    self.advance();
                    self.skip_newlines();
                    if self.check(&TokenKind::RightBrace)
                        || self.check(&TokenKind::Comma)
                        || self.is_at_end()
                    {
                        return Err(VantaError::new(
                            "expected expression after `...` in object literal",
                            key_tok.line,
                            key_tok.column,
                        ));
                    }
                    fields.push(ObjectField::Spread(self.parse_expression()?));
                } else {
                    let TokenKind::Identifier(key) = &key_tok.kind else {
                        return Err(VantaError::new(
                            "expected field name in object literal",
                            key_tok.line,
                            key_tok.column,
                        ));
                    };
                    let key = key.clone();
                    self.advance();
                    self.skip_newlines();
                    self.expect(&TokenKind::Colon).map_err(|_| {
                        VantaError::new(
                            format!("expected `:` after object field `{key}`"),
                            key_tok.line,
                            key_tok.column,
                        )
                    })?;
                    self.skip_newlines();
                    let value = self.parse_expression()?;
                    fields.push(ObjectField::Field(key, value));
                }
                self.skip_newlines();
                if self.check(&TokenKind::Comma) {
                    self.advance();
                    self.skip_newlines();
                    if self.check(&TokenKind::RightBrace) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        self.expect(&TokenKind::RightBrace).map_err(|_| {
            VantaError::new(
                "expected `}` to close object literal",
                brace.line,
                brace.column,
            )
        })?;
        Ok(Expr::Object { fields })
    }

    fn parse_array(&mut self) -> Result<Expr> {
        self.expect(&TokenKind::LeftBracket)?;
        let mut elements = Vec::new();
        self.skip_newlines();
        if !self.check(&TokenKind::RightBracket) {
            loop {
                self.skip_newlines();
                let spread_tok = self.peek().clone();
                if matches!(spread_tok.kind, TokenKind::Ellipsis) {
                    self.advance();
                    self.skip_newlines();
                    if self.check(&TokenKind::RightBracket)
                        || self.check(&TokenKind::Comma)
                        || self.is_at_end()
                    {
                        return Err(VantaError::new(
                            "expected expression after `...` in array literal",
                            spread_tok.line,
                            spread_tok.column,
                        ));
                    }
                    elements.push(ArrayElem::Spread(self.parse_expression()?));
                } else {
                    elements.push(ArrayElem::Expr(self.parse_expression()?));
                }
                self.skip_newlines();
                if self.check(&TokenKind::Comma) {
                    self.advance();
                    self.skip_newlines();
                    if self.check(&TokenKind::RightBracket) {
                        break;
                    }
                    continue;
                }
                break;
            }
        }
        self.expect(&TokenKind::RightBracket)?;
        Ok(Expr::Array(elements))
    }

    fn looks_like_lambda(&self) -> bool {
        if !matches!(self.peek().kind, TokenKind::LeftParen) {
            return false;
        }
        let mut i = 1;
        let mut depth = 1;
        while depth > 0 {
            match self.peek_at(i).kind {
                TokenKind::LeftParen => depth += 1,
                TokenKind::RightParen => depth -= 1,
                TokenKind::Eof => return false,
                _ => {}
            }
            i += 1;
        }
        while matches!(self.peek_at(i).kind, TokenKind::Newline) {
            i += 1;
        }
        matches!(self.peek_at(i).kind, TokenKind::FatArrow)
    }

    fn parse_lambda(&mut self, is_async: bool) -> Result<Expr> {
        let start = self.peek().clone();
        self.expect(&TokenKind::LeftParen)?;
        let params = self.parse_params()?;
        self.expect(&TokenKind::RightParen).map_err(|_| {
            VantaError::new(
                "expected `)` after lambda parameters",
                start.line,
                start.column,
            )
        })?;
        self.skip_newlines();
        self.expect(&TokenKind::FatArrow).map_err(|_| {
            VantaError::new("expected `=>` after lambda parameters", start.line, start.column)
        })?;
        self.skip_newlines();
        let body = self.parse_lambda_body()?;
        Ok(Expr::Lambda {
            params,
            return_type: None,
            body,
            is_async,
        })
    }

    fn parse_lambda_body(&mut self) -> Result<Vec<Stmt>> {
        if self.check(&TokenKind::LeftBrace) {
            let brace = self.advance().clone();
            let mut body = Vec::new();
            loop {
                self.skip_newlines();
                if self.check(&TokenKind::RightBrace) || self.is_at_end() {
                    break;
                }
                body.push(self.parse_statement()?);
            }
            self.expect(&TokenKind::RightBrace).map_err(|_| {
                VantaError::new(
                    "expected `}` to close lambda body",
                    brace.line,
                    brace.column,
                )
            })?;
            Ok(body)
        } else {
            let expr = self.parse_expression()?;
            Ok(vec![Stmt::Return {
                value: Some(expr),
                span: Span::at(1, 1),
            }])
        }
    }

    fn parse_paren_or_tuple(&mut self) -> Result<Expr> {
        self.expect(&TokenKind::LeftParen)?;
        self.skip_newlines();

        if self.check(&TokenKind::RightParen) {
            self.advance();
            return Ok(Expr::Tuple(vec![]));
        }

        let first = self.parse_expression()?;
        self.skip_newlines();

        if self.check(&TokenKind::Comma) {
            let mut elements = vec![first];
            while self.check(&TokenKind::Comma) {
                self.advance();
                self.skip_newlines();
                if self.check(&TokenKind::RightParen) {
                    break;
                }
                elements.push(self.parse_expression()?);
                self.skip_newlines();
            }
            self.expect(&TokenKind::RightParen)?;
            return Ok(Expr::Tuple(elements));
        }

        self.expect(&TokenKind::RightParen)?;
        Ok(first)
    }

    fn parse_call(&mut self, callee: Expr, line: usize, column: usize) -> Result<Expr> {
        self.expect(&TokenKind::LeftParen)?;
        let args = self.parse_arg_list()?;
        self.expect(&TokenKind::RightParen).map_err(|_| {
            VantaError::new("expected `)` after call arguments", line, column)
        })?;

        Ok(Expr::Call {
            callee: Box::new(callee),
            args,
        })
    }

    fn parse_super_call(&mut self) -> Result<Expr> {
        let super_tok = self.advance().clone();
        self.skip_newlines();

        let method = if self.check(&TokenKind::Dot) {
            self.advance();
            self.skip_newlines();
            let field_tok = self.peek().clone();
            let TokenKind::Identifier(name) = &field_tok.kind else {
                return Err(VantaError::new(
                    "expected method name after `super.`",
                    field_tok.line,
                    field_tok.column,
                ));
            };
            let name = name.clone();
            self.advance();
            self.skip_newlines();
            Some(name)
        } else {
            None
        };

        self.expect(&TokenKind::LeftParen).map_err(|_| {
            VantaError::new(
                "expected `(` after `super` or `super.method`",
                super_tok.line,
                super_tok.column,
            )
        })?;
        let args = self.parse_arg_list()?;
        self.expect(&TokenKind::RightParen).map_err(|_| {
            VantaError::new(
                "expected `)` after `super` arguments",
                super_tok.line,
                super_tok.column,
            )
        })?;

        Ok(Expr::SuperCall { method, args })
    }

    fn parse_arg_list(&mut self) -> Result<Vec<Expr>> {
        let mut args = Vec::new();
        if !self.check(&TokenKind::RightParen) {
            loop {
                self.skip_newlines();
                args.push(self.parse_expression()?);
                self.skip_newlines();
                if self.check(&TokenKind::Comma) {
                    self.advance();
                    continue;
                }
                break;
            }
        }
        Ok(args)
    }

    fn skip_newlines(&mut self) {
        while self.check(&TokenKind::Newline) {
            self.advance();
        }
    }

    fn expect(&mut self, expected: &TokenKind) -> Result<&Token> {
        if self.check(expected) {
            Ok(self.advance())
        } else {
            let token = self.peek();
            Err(VantaError::new(
                format!("expected {expected:?}, found {:?}", token.kind),
                token.line,
                token.column,
            ))
        }
    }

    fn check(&self, kind: &TokenKind) -> bool {
        std::mem::discriminant(&self.peek().kind) == std::mem::discriminant(kind)
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn peek_at(&self, offset: usize) -> &Token {
        self.tokens
            .get(self.pos + offset)
            .unwrap_or_else(|| self.tokens.last().expect("token stream has eof"))
    }

    fn advance(&mut self) -> &Token {
        if !self.is_at_end() {
            self.pos += 1;
        }
        &self.tokens[self.pos - 1]
    }

    fn is_at_end(&self) -> bool {
        matches!(self.peek().kind, TokenKind::Eof)
    }
}

fn pattern_is_concrete(pattern: &CasePattern) -> bool {
    matches!(pattern, CasePattern::Value(_))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;

    #[test]
    fn parses_typed_array() {
        let tokens = Lexer::new("var list: int[] = [1, 2, 3]")
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Var {
                pattern,
                type_annotation,
                initializer,
                ..
            } => {
                assert_eq!(pattern, &BindingPattern::Name("list".into()));
                assert_eq!(
                    type_annotation,
                    &Some(TypeExpr::Array(Box::new(TypeExpr::Named("int".into()))))
                );
                assert_eq!(
                    initializer,
                    &Expr::Array(vec![
                        ArrayElem::Expr(Expr::Number(1)),
                        ArrayElem::Expr(Expr::Number(2)),
                        ArrayElem::Expr(Expr::Number(3)),
                    ])
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_array_and_object_spread() {
        let tokens = Lexer::new("var xs = [...ys, 4]")
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Var { initializer, .. } => {
                assert_eq!(
                    initializer,
                    &Expr::Array(vec![
                        ArrayElem::Spread(Expr::Identifier("ys".into())),
                        ArrayElem::Expr(Expr::Number(4)),
                    ])
                );
            }
            other => panic!("unexpected: {other:?}"),
        }

        let tokens = Lexer::new("var o = { ...obj, x: 1 }")
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Var { initializer, .. } => match initializer {
                Expr::Object { fields } => {
                    assert_eq!(fields.len(), 2);
                    assert_eq!(
                        fields[0],
                        ObjectField::Spread(Expr::Identifier("obj".into()))
                    );
                    assert_eq!(
                        fields[1],
                        ObjectField::Field("x".into(), Expr::Number(1))
                    );
                }
                other => panic!("unexpected init: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }

        let err = Parser::new(Lexer::new("[...]").tokenize().unwrap())
            .parse()
            .unwrap_err()
            .message;
        assert!(err.contains("expected expression after `...`"));
    }

    #[test]
    fn parses_enum() {
        let source = r#"
enum Color = {
  Red = "Red",
  Blue,
  Green,
}
"#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Enum { name, variants } => {
                assert_eq!(name, "Color");
                assert_eq!(variants.len(), 3);
                assert_eq!(variants[0].name, "Red");
                assert_eq!(variants[0].value, Some(Expr::String("Red".into())));
                assert_eq!(variants[1].name, "Blue");
                assert!(variants[1].value.is_none());
                assert_eq!(variants[2].name, "Green");
                assert!(variants[2].value.is_none());
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_enum_rejects_duplicate_variant() {
        let source = r#"
enum Color = {
  Red,
  Red,
}
"#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        let err = Parser::new(tokens).parse().unwrap_err();
        assert!(err.message.contains("duplicate enum variant `Red`"));
    }

    #[test]
    fn parses_tuple() {
        let tokens = Lexer::new("var t = (1, 2, 3)").tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Var { initializer, .. } => {
                assert_eq!(
                    initializer,
                    &Expr::Tuple(vec![Expr::Number(1), Expr::Number(2), Expr::Number(3)])
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_for_loop() {
        let source = r#"
for index, item in list {
  print(item)
}
"#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::For { binders, .. } => {
                assert_eq!(
                    binders,
                    &ForBinders::IndexItem {
                        index: "index".into(),
                        item: "item".into(),
                    }
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_for_single_binder() {
        let tokens = Lexer::new("for item in list { print(item) }")
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::For { binders, .. } => {
                assert_eq!(binders, &ForBinders::Item("item".into()));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_builtin_decl() {
        let tokens = Lexer::new("builtin range(n: int) -> int[]")
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::BuiltinDecl {
                name,
                params,
                return_type,
            } => {
                assert_eq!(name, "range");
                assert_eq!(params.len(), 1);
                assert_eq!(
                    return_type,
                    &Some(TypeExpr::Array(Box::new(TypeExpr::Named("int".into()))))
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_while_iterate() {
        let source = r#"
while x iterate i {
  print(i)
}
"#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::While {
                index_name,
                condition,
                ..
            } => {
                assert_eq!(index_name.as_deref(), Some("i"));
                assert_eq!(condition, &Expr::Identifier("x".into()));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_if_elif_else() {
        let source = r#"
if a {
  print("a")
} elif b {
  print("b")
} else {
  print("c")
}
"#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::If {
                condition,
                elifs,
                else_body,
                ..
            } => {
                assert_eq!(condition, &Expr::Identifier("a".into()));
                assert_eq!(elifs.len(), 1);
                assert_eq!(elifs[0].0, Expr::Identifier("b".into()));
                assert!(else_body.is_some());
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_if_colon_suite() {
        let source = r#"
if a:
  print("a")
elif b:
  print("b")
else:
  print("c")
"#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::If {
                condition,
                then_body,
                elifs,
                else_body,
            } => {
                assert_eq!(condition, &Expr::Identifier("a".into()));
                assert_eq!(then_body.len(), 1);
                assert_eq!(elifs.len(), 1);
                assert!(else_body.is_some());
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_throw() {
        let tokens = Lexer::new(r#"throw "boom""#).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Throw(Expr::String(s)) => assert_eq!(s, "boom"),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_try_catch_variants() {
        let with_name = r#"
try {
  print(1)
} catch(error) {
  print(error.message)
}
"#;
        let tokens = Lexer::new(with_name).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Try { body, catch } => {
                assert_eq!(body.len(), 1);
                let catch = catch.as_ref().expect("expected catch");
                assert_eq!(catch.name.as_deref(), Some("error"));
                assert_eq!(catch.body.len(), 1);
            }
            other => panic!("unexpected: {other:?}"),
        }

        let bare = r#"
try {
  print(1)
} catch {
  print("failed")
}
"#;
        let tokens = Lexer::new(bare).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Try { catch, .. } => {
                let catch = catch.as_ref().expect("expected catch");
                assert!(catch.name.is_none());
                assert_eq!(catch.body.len(), 1);
            }
            other => panic!("unexpected: {other:?}"),
        }

        let no_catch = r#"
try {
  print(1)
}
print(2)
"#;
        let tokens = Lexer::new(no_catch).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        assert_eq!(program.statements.len(), 2);
        match &program.statements[0] {
            Stmt::Try { catch, .. } => assert!(catch.is_none()),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_match_case_default() {
        let source = r#"
match first a, b {
  case (1, 2) { print("exact") }
  case (1, 2)? { print("soft") }
  case (?x, ?) { print(x) }
  case sum(10) { print("sum") }
  default { print("other") }
}
"#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Match {
                first,
                scrutinees,
                arms,
                default_body,
            } => {
                assert!(*first);
                assert_eq!(scrutinees.len(), 2);
                assert_eq!(arms.len(), 4);
                assert!(matches!(
                    &arms[0].pattern,
                    CasePattern::Tuple { soft: false, elements } if elements.len() == 2
                ));
                assert!(matches!(
                    &arms[1].pattern,
                    CasePattern::Tuple { soft: true, .. }
                ));
                assert!(matches!(
                    &arms[2].pattern,
                    CasePattern::Tuple {
                        elements,
                        ..
                    } if matches!(&elements[0], CasePattern::Capture(name) if name == "x")
                ));
                assert!(matches!(&arms[3].pattern, CasePattern::Sum(_)));
                assert!(default_body.is_some());
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_logical_operators() {
        let tokens = Lexer::new("if a and b or not c && d || !e { }")
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::If { condition, .. } => {
                assert_eq!(
                    condition,
                    &Expr::Binary {
                        left: Box::new(Expr::Binary {
                            left: Box::new(Expr::Binary {
                                left: Box::new(Expr::Identifier("a".into())),
                                op: BinaryOp::And,
                                right: Box::new(Expr::Identifier("b".into())),
                            }),
                            op: BinaryOp::Or,
                            right: Box::new(Expr::Binary {
                                left: Box::new(Expr::UnaryNot(Box::new(Expr::Identifier(
                                    "c".into()
                                )))),
                                op: BinaryOp::And,
                                right: Box::new(Expr::Identifier("d".into())),
                            }),
                        }),
                        op: BinaryOp::Or,
                        right: Box::new(Expr::UnaryNot(Box::new(Expr::Identifier("e".into())))),
                    }
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_ternary_right_associative() {
        let tokens = Lexer::new(r#"var text = a ? "b" : c ? "d" : "e""#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Var { initializer, .. } => {
                assert_eq!(
                    initializer,
                    &Expr::Ternary {
                        condition: Box::new(Expr::Identifier("a".into())),
                        then_expr: Box::new(Expr::String("b".into())),
                        else_expr: Box::new(Expr::Ternary {
                            condition: Box::new(Expr::Identifier("c".into())),
                            then_expr: Box::new(Expr::String("d".into())),
                            else_expr: Box::new(Expr::String("e".into())),
                        }),
                    }
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_export_forms() {
        let tokens = Lexer::new(
            "export *\nexport *:func\nexport *:var\nexport *:interface\nexport *:type\nexport name",
        )
        .tokenize()
        .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        assert_eq!(program.statements[0], Stmt::ExportStar(ExportStarKind::All));
        assert_eq!(
            program.statements[1],
            Stmt::ExportStar(ExportStarKind::Funcs)
        );
        assert_eq!(
            program.statements[2],
            Stmt::ExportStar(ExportStarKind::Vars)
        );
        assert_eq!(
            program.statements[3],
            Stmt::ExportStar(ExportStarKind::Interfaces)
        );
        assert_eq!(
            program.statements[4],
            Stmt::ExportStar(ExportStarKind::Types)
        );
        assert_eq!(
            program.statements[5],
            Stmt::ExportName("name".into())
        );

        let tokens = Lexer::new("export func f() {}\nexport var x = 1")
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Func { name, exported, .. } => {
                assert_eq!(name, "f");
                assert!(*exported);
            }
            other => panic!("unexpected: {other:?}"),
        }
        match &program.statements[1] {
            Stmt::Var {
                pattern,
                exported,
                ..
            } => {
                assert_eq!(pattern, &BindingPattern::Name("x".into()));
                assert!(*exported);
            }
            other => panic!("unexpected: {other:?}"),
        }

        let tokens = Lexer::new(
            r#"
export interface Point {
  x: int
  y: int
}
export type Id = string | int
"#,
        )
        .tokenize()
        .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Interface {
                name,
                free,
                fields,
                exported,
            } => {
                assert_eq!(name, "Point");
                assert!(!*free);
                assert_eq!(fields.len(), 2);
                assert!(*exported);
            }
            other => panic!("unexpected: {other:?}"),
        }
        match &program.statements[1] {
            Stmt::TypeAlias { name, ty, exported } => {
                assert_eq!(name, "Id");
                assert!(*exported);
                assert_eq!(
                    ty,
                    &TypeExpr::Union(vec![
                        TypeExpr::Named("string".into()),
                        TypeExpr::Named("int".into()),
                    ])
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_import_and_member_call() {
        let tokens = Lexer::new(r#"import method from "test" as m"#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        assert_eq!(
            program.statements[0],
            Stmt::Import {
                kind: ImportKind::Named("method".into()),
                path: "test".into(),
                alias: "m".into(),
            }
        );

        let tokens = Lexer::new(r#"import * from "test.vnt" as test"#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        assert_eq!(
            program.statements[0],
            Stmt::Import {
                kind: ImportKind::Star,
                path: "test.vnt".into(),
                alias: "test".into(),
            }
        );

        let tokens = Lexer::new(r#"import random from "random""#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        assert_eq!(
            program.statements[0],
            Stmt::Import {
                kind: ImportKind::Star,
                path: "random".into(),
                alias: "random".into(),
            }
        );

        let tokens = Lexer::new(r#"import i:Point from "geo""#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        assert_eq!(
            program.statements[0],
            Stmt::Import {
                kind: ImportKind::Interface("Point".into()),
                path: "geo".into(),
                alias: "Point".into(),
            }
        );

        let tokens = Lexer::new(r#"import t:Id from "geo" as Ident"#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        assert_eq!(
            program.statements[0],
            Stmt::Import {
                kind: ImportKind::TypeAlias("Id".into()),
                path: "geo".into(),
                alias: "Ident".into(),
            }
        );

        // Bare `import i from "..."` remains a whole-module import.
        let tokens = Lexer::new(r#"import i from "mod""#).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        assert_eq!(
            program.statements[0],
            Stmt::Import {
                kind: ImportKind::Star,
                path: "mod".into(),
                alias: "i".into(),
            }
        );

        let tokens = Lexer::new("test.method1()").tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Expr(Expr::Call { callee, args }) => {
                assert!(args.is_empty());
                assert_eq!(
                    callee.as_ref(),
                    &Expr::Member {
                        object: Box::new(Expr::Identifier("test".into())),
                        field: "method1".into(),
                    }
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_interface_and_object_literal() {
        let source = r#"
interface free Test {
  x: string
  y: int[]
  t: any;
}

var obj: Test = {
  x: "test",
  y: [1, 2, 3],
  t: 10,
}

obj.h = 10
"#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Interface {
                name,
                free,
                fields,
                exported,
            } => {
                assert_eq!(name, "Test");
                assert!(*free);
                assert!(!*exported);
                assert_eq!(fields.len(), 3);
                assert_eq!(fields[2].0, "t");
                assert_eq!(fields[2].1, TypeExpr::Named("any".into()));
            }
            other => panic!("unexpected: {other:?}"),
        }
        match &program.statements[1] {
            Stmt::Var {
                type_annotation,
                initializer,
                ..
            } => {
                assert_eq!(type_annotation, &Some(TypeExpr::Named("Test".into())));
                match initializer {
                    Expr::Object { fields } => assert_eq!(fields.len(), 3),
                    other => panic!("unexpected init: {other:?}"),
                }
            }
            other => panic!("unexpected: {other:?}"),
        }
        match &program.statements[2] {
            Stmt::Assign {
                target: AssignTarget::Member { field, .. },
                ..
            } => assert_eq!(field, "h"),
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_sealed_interface() {
        let tokens = Lexer::new("interface Point {\n  x: int\n  y: int\n}")
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Interface {
                name,
                free,
                fields,
                exported,
            } => {
                assert_eq!(name, "Point");
                assert!(!*free);
                assert!(!*exported);
                assert_eq!(fields.len(), 2);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_blueprint_with_field_and_constructor() {
        let source = r#"
blueprint Counter {
  private var value: int = 0

  public func constructor(this, start: int) {
    this.value = start
  }
}
"#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Blueprint {
                name,
                parent,
                fields,
                methods,
            } => {
                assert_eq!(name, "Counter");
                assert!(parent.is_none());
                assert_eq!(fields.len(), 1);
                assert_eq!(fields[0].name, "value");
                assert_eq!(fields[0].visibility, Visibility::Private);
                assert_eq!(methods.len(), 1);
                assert_eq!(methods[0].name, "constructor");
                assert_eq!(methods[0].visibility, Visibility::Public);
                assert_eq!(methods[0].params[0].name, "this");
                assert_eq!(methods[0].params[1].name, "start");
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_blueprint_parent_and_open_private() {
        let sealed = Lexer::new(
            r#"
blueprint Child(Parent) {
  public func constructor(this) {}
}
"#,
        )
        .tokenize()
        .unwrap();
        let program = Parser::new(sealed).parse().unwrap();
        match &program.statements[0] {
            Stmt::Blueprint { parent, .. } => {
                let parent = parent.as_ref().unwrap();
                assert_eq!(parent.name, "Parent");
                assert!(!parent.inherit_private);
            }
            other => panic!("unexpected: {other:?}"),
        }

        let open = Lexer::new(
            r#"
blueprint Child(Parent:*) {
  public func constructor(this) {
    super(this)
  }
}
"#,
        )
        .tokenize()
        .unwrap();
        let program = Parser::new(open).parse().unwrap();
        match &program.statements[0] {
            Stmt::Blueprint { parent, methods, .. } => {
                let parent = parent.as_ref().unwrap();
                assert_eq!(parent.name, "Parent");
                assert!(parent.inherit_private);
                match &methods[0].body[0] {
                    Stmt::Expr(Expr::SuperCall { method, args }) => {
                        assert!(method.is_none());
                        assert_eq!(args.len(), 1);
                    }
                    other => panic!("unexpected body: {other:?}"),
                }
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_data_blueprint() {
        let tokens = Lexer::new(
            r#"data blueprint NamedPoint(z: int*, label?: string*)[Point:*]"#,
        )
        .tokenize()
        .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::DataBlueprint {
                name,
                parent,
                fields,
            } => {
                assert_eq!(name, "NamedPoint");
                let parent = parent.as_ref().unwrap();
                assert_eq!(parent.name, "Point");
                assert!(parent.inherit_private);
                assert_eq!(fields.len(), 2);
                assert_eq!(fields[0].name, "z");
                assert!(fields[0].public);
                assert!(!fields[0].optional);
                assert_eq!(fields[1].name, "label");
                assert!(fields[1].public);
                assert!(fields[1].optional);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn blueprint_requires_this_first_param() {
        let source = r#"
blueprint Bad {
  public func constructor() {}
}
"#;
        let tokens = Lexer::new(source).tokenize().unwrap();
        let err = Parser::new(tokens).parse().unwrap_err();
        assert!(err.message.contains("must take `this`"));
    }

    #[test]
    fn parses_read_statement_and_call() {
        let tokens = Lexer::new(r#"read "file.txt" as text"#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        assert_eq!(
            program.statements[0],
            Stmt::Read {
                path: "file.txt".into(),
                name: "text".into(),
            }
        );

        let tokens = Lexer::new(r#"var text: string = read("file.txt")"#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Var { initializer, .. } => match initializer {
                Expr::Call { callee, args } => {
                    assert_eq!(callee.as_ref(), &Expr::Identifier("read".into()));
                    assert_eq!(args, &[Expr::String("file.txt".into())]);
                }
                other => panic!("unexpected init: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_map_type_literal_and_index_assign() {
        let tokens = Lexer::new(
            r#"
var m: map[string, int] = map { "a": 1, "b": 2 }
m["c"] = 3
"#,
        )
        .tokenize()
        .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Var {
                type_annotation: Some(ty),
                initializer: Expr::Map { entries },
                ..
            } => {
                assert_eq!(
                    ty,
                    &TypeExpr::Map {
                        key: Box::new(TypeExpr::Named("string".into())),
                        value: Box::new(TypeExpr::Named("int".into())),
                    }
                );
                assert_eq!(entries.len(), 2);
            }
            other => panic!("unexpected: {other:?}"),
        }
        match &program.statements[1] {
            Stmt::Assign {
                target: AssignTarget::Index { .. },
                op: AssignOp::Assign,
                ..
            } => {}
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_union_types_and_aliases() {
        let tokens = Lexer::new(
            r#"
type Id = string | number | null
var x: (string | int)[] = ["a", 1]
func f() -> void {}
"#,
        )
        .tokenize()
        .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::TypeAlias { name, ty, exported } => {
                assert_eq!(name, "Id");
                assert!(!*exported);
                assert_eq!(
                    ty,
                    &TypeExpr::Union(vec![
                        TypeExpr::Named("string".into()),
                        TypeExpr::Named("number".into()),
                        TypeExpr::Named("null".into()),
                    ])
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
        match &program.statements[1] {
            Stmt::Var {
                type_annotation: Some(ty),
                ..
            } => {
                assert_eq!(
                    ty,
                    &TypeExpr::Array(Box::new(TypeExpr::Union(vec![
                        TypeExpr::Named("string".into()),
                        TypeExpr::Named("int".into()),
                    ])))
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
        match &program.statements[2] {
            Stmt::Func {
                return_type: Some(ty),
                ..
            } => {
                assert_eq!(ty, &TypeExpr::Named("void".into()));
            }
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn type_builtin_call_still_parses() {
        let tokens = Lexer::new(r#"print(type(1))"#).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Expr(Expr::Call { .. }) => {}
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_async_func_lambda_and_await() {
        let tokens = Lexer::new(
            r#"
async func f() {
  return await g()
}
var h = async (x) => await x
"#,
        )
        .tokenize()
        .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Func {
                is_async: true,
                body,
                ..
            } => match &body[0] {
                Stmt::Return {
                    value: Some(Expr::Await(_)),
                    ..
                } => {}
                other => panic!("unexpected body: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
        match &program.statements[1] {
            Stmt::Var {
                initializer:
                    Expr::Lambda {
                        is_async: true,
                        body,
                        ..
                    },
                ..
            } => match &body[0] {
                Stmt::Return {
                    value: Some(Expr::Await(_)),
                    ..
                } => {}
                other => panic!("unexpected lambda body: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_interpolated_string() {
        let tokens = Lexer::new(r#"print(f"Hello, {name}!")"#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Expr(Expr::Call { args, .. }) => match &args[0] {
                Expr::Interpolated(parts) => {
                    assert_eq!(parts.len(), 3);
                    assert_eq!(parts[0], InterpPart::Text("Hello, ".into()));
                    assert_eq!(parts[1], InterpPart::Expr(Expr::Identifier("name".into())));
                    assert_eq!(parts[2], InterpPart::Text("!".into()));
                }
                other => panic!("unexpected arg: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_interpolated_expression_hole() {
        let tokens = Lexer::new(r#"print(f"sum={1 + 2}")"#).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Expr(Expr::Call { args, .. }) => match &args[0] {
                Expr::Interpolated(parts) => {
                    assert_eq!(parts[0], InterpPart::Text("sum=".into()));
                    assert_eq!(
                        parts[1],
                        InterpPart::Expr(Expr::Binary {
                            left: Box::new(Expr::Number(1)),
                            op: BinaryOp::Add,
                            right: Box::new(Expr::Number(2)),
                        })
                    );
                    assert_eq!(parts[2], InterpPart::Text("".into()));
                }
                other => panic!("unexpected arg: {other:?}"),
            },
            other => panic!("unexpected: {other:?}"),
        }
    }

    #[test]
    fn parses_like_conversion() {
        let tokens = Lexer::new(r#"return 10 like string"#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Return {
                value: Some(expr), ..
            } => {
                assert_eq!(
                    expr,
                    &Expr::Like {
                        value: Box::new(Expr::Number(10)),
                        ty: TypeExpr::Named("string".into()),
                    }
                );
            }
            other => panic!("unexpected: {other:?}"),
        }

        let tokens = Lexer::new(r#"print(10 + 5 like string)"#)
            .tokenize()
            .unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        match &program.statements[0] {
            Stmt::Expr(Expr::Call { args, .. }) => {
                assert_eq!(
                    &args[0],
                    &Expr::Binary {
                        left: Box::new(Expr::Number(10)),
                        op: BinaryOp::Add,
                        right: Box::new(Expr::Like {
                            value: Box::new(Expr::Number(5)),
                            ty: TypeExpr::Named("string".into()),
                        }),
                    }
                );
            }
            other => panic!("unexpected: {other:?}"),
        }
    }
}
