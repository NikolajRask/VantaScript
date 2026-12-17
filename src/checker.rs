use crate::ast::{
    ArrayElem, AssignOp, AssignTarget, BinaryOp, BindingPattern, Expr, ForBinders, ImportKind, Param,
    Program, Span, Stmt, TypeExpr,
};
use crate::error::VantaError;
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::token::{Token, TokenKind};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Error => "error",
            Severity::Warning => "warning",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub message: String,
    pub span: Span,
}

impl Diagnostic {
    pub fn error(message: impl Into<String>, span: Span) -> Self {
        Self {
            severity: Severity::Error,
            message: message.into(),
            span,
        }
    }

    pub fn warning(message: impl Into<String>, span: Span) -> Self {
        Self {
            severity: Severity::Warning,
            message: message.into(),
            span,
        }
    }

    pub fn from_vanta_error(err: &VantaError) -> Self {
        Self::error(
            err.message.clone(),
            Span::at(err.line.max(1), err.column.max(1)),
        )
    }
}

impl std::fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} at {}:{}: {}",
            self.severity.as_str(),
            self.span.line,
            self.span.column,
            self.message
        )
    }
}

/// Lex, parse, and statically check source. Lex/parse failures become a single error diagnostic.
///
/// `from_path` is the source file path (used to resolve relative type/interface imports).
pub fn check_source(source: &str, from_path: Option<&Path>) -> Vec<Diagnostic> {
    let tokens = match Lexer::new(source).tokenize() {
        Ok(t) => t,
        Err(err) => return vec![Diagnostic::from_vanta_error(&err)],
    };
    let program = match Parser::new(tokens).parse() {
        Ok(p) => p,
        Err(err) => return vec![Diagnostic::from_vanta_error(&err)],
    };
    check_program(&program, from_path)
}

pub fn check_program(program: &Program, from_path: Option<&Path>) -> Vec<Diagnostic> {
    let mut checker = Checker::new(from_path);
    checker.check_stmts(&program.statements);
    checker.diagnostics
}

/// Formatted hover text for the identifier at `line`:`column` (1-based).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HoverInfo {
    pub contents: String,
}

/// Resolve hover information for the identifier covering `line`:`column` (1-based).
///
/// `from_path` is the importing file (used to resolve relative `import … from "…"` paths).
pub fn hover_at(
    source: &str,
    line: usize,
    column: usize,
    from_path: Option<&Path>,
) -> Option<HoverInfo> {
    let tokens = Lexer::new(source).tokenize().ok()?;
    let name = identifier_at(&tokens, line, column)?;
    let program = Parser::new(tokens.clone()).parse().ok()?;
    let index = HoverIndex::build(&program, &tokens, from_path);
    index.lookup(&name, line, column).map(|contents| HoverInfo { contents })
}

fn identifier_at(tokens: &[Token], line: usize, column: usize) -> Option<String> {
    for tok in tokens {
        let TokenKind::Identifier(name) = &tok.kind else {
            continue;
        };
        if tok.line != line {
            continue;
        }
        let start = tok.column;
        let end = start + name.len();
        if column >= start && column < end {
            return Some(name.clone());
        }
        // Allow hovering at the end of the identifier (exclusive end in some editors).
        if column == end {
            return Some(name.clone());
        }
    }
    None
}

fn is_builtin_type_name(name: &str) -> bool {
    matches!(
        name,
        "string"
            | "int"
            | "float"
            | "number"
            | "bool"
            | "null"
            | "any"
            | "function"
            | "unknown"
            | "void"
    )
}

fn format_type(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::Named(name) => name.clone(),
        TypeExpr::Array(inner) => format!("{}[]", format_type(inner)),
        TypeExpr::Map { key, value } => {
            format!("map[{}, {}]", format_type(key), format_type(value))
        }
        TypeExpr::Tuple(parts) => {
            let inner = parts.iter().map(format_type).collect::<Vec<_>>().join(", ");
            format!("({inner})")
        }
        TypeExpr::Union(parts) => parts
            .iter()
            .map(format_type)
            .collect::<Vec<_>>()
            .join(" | "),
    }
}

struct Binding {
    /// Declared annotation when present; `None` means fully dynamic.
    declared: Option<TypeExpr>,
}

struct Checker {
    scopes: Vec<HashMap<String, Binding>>,
    type_aliases: HashMap<String, TypeExpr>,
    named_types: HashSet<String>,
    diagnostics: Vec<Diagnostic>,
    /// Importing file path for resolving `import t:` / `import i:`.
    from_path: Option<PathBuf>,
    /// Stack of expected function return types (`None` = unannotated).
    expected_returns: Vec<Option<(String, TypeExpr)>>,
    /// Top-level and `async` bodies allow `await`; sync functions do not.
    await_allowed: bool,
}

impl Checker {
    fn new(from_path: Option<&Path>) -> Self {
        Self {
            scopes: vec![HashMap::new()],
            type_aliases: HashMap::new(),
            named_types: HashSet::new(),
            diagnostics: Vec::new(),
            from_path: from_path.map(|p| p.to_path_buf()),
            expected_returns: Vec::new(),
            await_allowed: true,
        }
    }

    fn push_scope(&mut self) {
        self.scopes.push(HashMap::new());
    }

    fn pop_scope(&mut self) {
        self.scopes.pop();
    }

    fn declare(&mut self, name: String, declared: Option<TypeExpr>) {
        if let Some(scope) = self.scopes.last_mut() {
            scope.insert(name, Binding { declared });
        }
    }

    fn declare_global(&mut self, name: String, declared: Option<TypeExpr>) {
        if let Some(scope) = self.scopes.first_mut() {
            scope.insert(name, Binding { declared });
        }
    }

    fn declare_binding_pattern(
        &mut self,
        pattern: &BindingPattern,
        declared: Option<TypeExpr>,
        global: bool,
    ) {
        match pattern {
            BindingPattern::Name(name) => {
                if global {
                    self.declare_global(name.clone(), declared);
                } else {
                    self.declare(name.clone(), declared);
                }
            }
            BindingPattern::Tuple(parts) => {
                for part in parts {
                    self.declare_binding_pattern(part, None, global);
                }
            }
            BindingPattern::Object(fields) => {
                for (_, part) in fields {
                    self.declare_binding_pattern(part, None, global);
                }
            }
        }
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
        for scope in self.scopes.iter().rev() {
            if let Some(b) = scope.get(name) {
                return Some(b);
            }
        }
        None
    }

    fn lookup_global(&self, name: &str) -> Option<&Binding> {
        self.scopes.first().and_then(|scope| scope.get(name))
    }

    fn resolve_type(&self, ty: &TypeExpr) -> Option<TypeExpr> {
        self.resolve_type_inner(ty, &mut HashSet::new())
    }

    fn resolve_type_inner(
        &self,
        ty: &TypeExpr,
        stack: &mut HashSet<String>,
    ) -> Option<TypeExpr> {
        match ty {
            TypeExpr::Named(name) => {
                if let Some(aliased) = self.type_aliases.get(name) {
                    if !stack.insert(name.clone()) {
                        return None;
                    }
                    let resolved = self.resolve_type_inner(aliased, stack)?;
                    stack.remove(name);
                    Some(resolved)
                } else {
                    Some(TypeExpr::Named(name.clone()))
                }
            }
            TypeExpr::Array(inner) => Some(TypeExpr::Array(Box::new(
                self.resolve_type_inner(inner, stack)?,
            ))),
            TypeExpr::Map { key, value } => Some(TypeExpr::Map {
                key: Box::new(self.resolve_type_inner(key, stack)?),
                value: Box::new(self.resolve_type_inner(value, stack)?),
            }),
            TypeExpr::Tuple(parts) => {
                let mut out = Vec::with_capacity(parts.len());
                for part in parts {
                    out.push(self.resolve_type_inner(part, stack)?);
                }
                Some(TypeExpr::Tuple(out))
            }
            TypeExpr::Union(parts) => {
                let mut out = Vec::with_capacity(parts.len());
                for part in parts {
                    out.push(self.resolve_type_inner(part, stack)?);
                }
                Some(TypeExpr::Union(out))
            }
        }
    }

    fn check_stmts(&mut self, stmts: &[Stmt]) {
        for stmt in stmts {
            self.check_stmt(stmt);
        }
    }

    fn check_stmt(&mut self, stmt: &Stmt) {
        match stmt {
            Stmt::TypeAlias { name, ty, .. } => {
                if !is_builtin_type_name(name) {
                    self.type_aliases.insert(name.clone(), ty.clone());
                    self.named_types.insert(name.clone());
                }
            }
            Stmt::Interface { name, .. } => {
                self.named_types.insert(name.clone());
            }
            Stmt::Blueprint { name, .. } | Stmt::DataBlueprint { name, .. } => {
                self.named_types.insert(name.clone());
            }
            Stmt::Enum { name, .. } => {
                self.named_types.insert(name.clone());
            }
            Stmt::Var {
                pattern,
                type_annotation,
                initializer,
                global,
                span,
                ..
            } => {
                self.check_expr_awaits(initializer);
                if let (BindingPattern::Name(name), Some(expected)) = (pattern, type_annotation) {
                    if let Some(got) = self.infer_expr(initializer) {
                        self.check_assignability(name, expected, &got, *span);
                    }
                }
                self.declare_binding_pattern(pattern, type_annotation.clone(), *global);
            }
            Stmt::Assign {
                target,
                op,
                value,
                span,
            } => {
                self.check_expr_awaits(value);
                if let AssignTarget::Name(name) = target {
                    if let Some(binding) = self.lookup(name) {
                        if let Some(expected) = binding.declared.clone() {
                            let rhs_ty = match op {
                                AssignOp::Assign => self.infer_expr(value),
                                // Compound assign: result type is hard; stay silent unless we
                                // can infer a clear RHS literal type and still check the
                                // combined result conservatively by requiring the RHS alone
                                // to match for `+=` on annotated vars only when both sides
                                // are known — skip for now (silent).
                                _ => None,
                            };
                            if let Some(got) = rhs_ty {
                                self.check_assignability(name, &expected, &got, *span);
                            }
                        }
                    }
                }
            }
            Stmt::GlobalModify { name, value, span } => {
                if let Some(binding) = self.lookup_global(name) {
                    if let Some(expected) = binding.declared.clone() {
                        if let Some(got) = self.infer_expr(value) {
                            self.check_assignability(name, &expected, &got, *span);
                        }
                    }
                }
            }
            Stmt::Func {
                name,
                params,
                return_type,
                body,
                is_async,
                ..
            } => {
                // Functions are `function`-typed bindings when referenced.
                self.declare(
                    name.clone(),
                    Some(TypeExpr::Named("function".into())),
                );
                self.push_scope();
                for param in params {
                    self.declare(param.name.clone(), param.type_annotation.clone());
                }
                self.expected_returns
                    .push(return_type.clone().map(|ty| (name.clone(), ty)));
                let prev_await = self.await_allowed;
                self.await_allowed = *is_async;
                self.check_stmts(body);
                self.await_allowed = prev_await;
                self.expected_returns.pop();
                self.pop_scope();
            }
            Stmt::For {
                binders,
                body,
                ..
            } => {
                self.push_scope();
                match binders {
                    ForBinders::Item(name) => self.declare(name.clone(), None),
                    ForBinders::IndexItem { index, item } => {
                        self.declare(index.clone(), Some(TypeExpr::Named("int".into())));
                        self.declare(item.clone(), None);
                    }
                    ForBinders::Destructure(pattern) => {
                        self.declare_binding_pattern(pattern, None, false);
                    }
                }
                self.check_stmts(body);
                self.pop_scope();
            }
            Stmt::While {
                index_name, body, ..
            } => {
                self.push_scope();
                if let Some(index) = index_name {
                    self.declare(index.clone(), Some(TypeExpr::Named("int".into())));
                }
                self.check_stmts(body);
                self.pop_scope();
            }
            Stmt::If {
                then_body,
                elifs,
                else_body,
                ..
            } => {
                self.push_scope();
                self.check_stmts(then_body);
                self.pop_scope();
                for (_, body) in elifs {
                    self.push_scope();
                    self.check_stmts(body);
                    self.pop_scope();
                }
                if let Some(body) = else_body {
                    self.push_scope();
                    self.check_stmts(body);
                    self.pop_scope();
                }
            }
            Stmt::Match {
                arms,
                default_body,
                ..
            } => {
                for arm in arms {
                    self.push_scope();
                    self.check_stmts(&arm.body);
                    self.pop_scope();
                }
                if let Some(body) = default_body {
                    self.push_scope();
                    self.check_stmts(body);
                    self.pop_scope();
                }
            }
            Stmt::Try { body, catch } => {
                self.push_scope();
                self.check_stmts(body);
                self.pop_scope();
                if let Some(catch) = catch {
                    self.push_scope();
                    if let Some(name) = &catch.name {
                        self.declare(name.clone(), None);
                    }
                    self.check_stmts(&catch.body);
                    self.pop_scope();
                }
            }
            Stmt::Expr(Expr::Lambda {
                params,
                return_type,
                body,
                is_async,
            }) => {
                self.push_scope();
                for param in params {
                    self.declare(param.name.clone(), param.type_annotation.clone());
                }
                self.expected_returns
                    .push(return_type.clone().map(|ty| ("<lambda>".into(), ty)));
                let prev_await = self.await_allowed;
                self.await_allowed = *is_async;
                self.check_stmts(body);
                self.await_allowed = prev_await;
                self.expected_returns.pop();
                self.pop_scope();
            }
            Stmt::Expr(expr) => {
                self.check_expr_awaits(expr);
            }
            Stmt::Return { value, span } => {
                if let Some(expr) = value {
                    self.check_expr_awaits(expr);
                }
                self.check_return(value.as_ref(), *span);
            }
            Stmt::Import {
                kind,
                path,
                alias,
                ..
            } => match kind {
                crate::ast::ImportKind::Interface(exported_name) => {
                    if !is_builtin_type_name(alias) {
                        self.named_types.insert(alias.clone());
                        // Field shapes aren't checked statically yet; name is enough.
                        let _ = exported_name;
                        let _ = path;
                    }
                }
                crate::ast::ImportKind::TypeAlias(exported_name) => {
                    if !is_builtin_type_name(alias) {
                        self.named_types.insert(alias.clone());
                        if let Some(ty) = load_module_type_alias(
                            self.from_path.as_deref(),
                            path,
                            exported_name,
                        ) {
                            self.type_aliases.insert(alias.clone(), ty);
                        }
                    }
                }
                crate::ast::ImportKind::Named(_) | crate::ast::ImportKind::Star => {}
            },
            Stmt::Break
            | Stmt::Continue
            | Stmt::Throw(_)
            | Stmt::ExportStar(_)
            | Stmt::ExportName(_)
            | Stmt::BuiltinDecl { .. }
            | Stmt::Read { .. } => {}
        }
    }

    fn check_expr_awaits(&mut self, expr: &Expr) {
        match expr {
            Expr::Await(inner) => {
                if !self.await_allowed {
                    self.diagnostics.push(Diagnostic::error(
                        "`await` is only allowed at top level or inside an `async` function",
                        Span::at(1, 1),
                    ));
                }
                self.check_expr_awaits(inner);
            }
            Expr::Lambda {
                params: _,
                return_type: _,
                body,
                is_async,
            } => {
                let prev = self.await_allowed;
                self.await_allowed = *is_async;
                self.check_stmts(body);
                self.await_allowed = prev;
            }
            Expr::Interpolated(parts) => {
                for part in parts {
                    if let crate::ast::InterpPart::Expr(inner) = part {
                        self.check_expr_awaits(inner);
                    }
                }
            }
            Expr::Array(items) => {
                for item in items {
                    match item {
                        ArrayElem::Expr(e) | ArrayElem::Spread(e) => self.check_expr_awaits(e),
                    }
                }
            }
            Expr::Tuple(items) => {
                for item in items {
                    self.check_expr_awaits(item);
                }
            }
            Expr::Object { fields } => {
                for field in fields {
                    match field {
                        crate::ast::ObjectField::Field(_, e)
                        | crate::ast::ObjectField::Spread(e) => self.check_expr_awaits(e),
                    }
                }
            }
            Expr::Map { entries } => {
                for (k, v) in entries {
                    self.check_expr_awaits(k);
                    self.check_expr_awaits(v);
                }
            }
            Expr::Index { object, index } => {
                self.check_expr_awaits(object);
                self.check_expr_awaits(index);
            }
            Expr::Member { object, .. } => self.check_expr_awaits(object),
            Expr::UnaryNeg(inner) | Expr::UnaryNot(inner) => self.check_expr_awaits(inner),
            Expr::Like { value, .. } => self.check_expr_awaits(value),
            Expr::Binary { left, right, .. } => {
                self.check_expr_awaits(left);
                self.check_expr_awaits(right);
            }
            Expr::Ternary {
                condition,
                then_expr,
                else_expr,
            } => {
                self.check_expr_awaits(condition);
                self.check_expr_awaits(then_expr);
                self.check_expr_awaits(else_expr);
            }
            Expr::Call { callee, args } => {
                self.check_expr_awaits(callee);
                for arg in args {
                    self.check_expr_awaits(arg);
                }
            }
            Expr::SuperCall { args, .. } => {
                for arg in args {
                    self.check_expr_awaits(arg);
                }
            }
            Expr::String(_)
            | Expr::Number(_)
            | Expr::Float(_)
            | Expr::Bool(_)
            | Expr::Null
            | Expr::Identifier(_) => {}
        }
    }

    fn check_return(&mut self, value: Option<&Expr>, span: Span) {
        let Some(Some((func_name, expected))) = self.expected_returns.last().cloned() else {
            return;
        };

        let got = match value {
            Some(expr) => match self.infer_expr(expr) {
                Some(ty) => ty,
                None => return, // can't infer — stay silent
            },
            None => TypeExpr::Named("null".into()),
        };

        let Some(expected) = self.resolve_type(&expected) else {
            return;
        };
        let Some(got) = self.resolve_type(&got) else {
            return;
        };

        // `void` accepts bare `return` / `return null`.
        if matches!(&expected, TypeExpr::Named(n) if n == "void")
            && matches!(&got, TypeExpr::Named(n) if n == "null" || n == "void")
        {
            return;
        }

        if self.type_compatible(&expected, &got) {
            return;
        }

        self.diagnostics.push(Diagnostic::warning(
            format!(
                "return type mismatch for `{func_name}`: expected `{}`, got `{}`",
                format_type(&expected),
                format_type(&got)
            ),
            span,
        ));
    }

    fn check_assignability(&mut self, name: &str, expected: &TypeExpr, got: &TypeExpr, span: Span) {
        let Some(expected) = self.resolve_type(expected) else {
            return;
        };
        let Some(got) = self.resolve_type(got) else {
            return;
        };
        if self.type_compatible(&expected, &got) {
            return;
        }
        self.diagnostics.push(Diagnostic::warning(
            format!(
                "type mismatch for `{name}`: expected `{}`, got `{}`",
                format_type(&expected),
                format_type(&got)
            ),
            span,
        ));
    }

    /// Whether a value of type `got` may be assigned to a binding of type `expected`.
    fn type_compatible(&self, expected: &TypeExpr, got: &TypeExpr) -> bool {
        match expected {
            TypeExpr::Named(name) if name == "any" || name == "unknown" => true,
            TypeExpr::Union(parts) => parts.iter().any(|part| self.type_compatible(part, got)),
            _ => match got {
                // `any` escapes the checker; `unknown` only flows into any/unknown (above).
                TypeExpr::Named(name) if name == "any" => true,
                TypeExpr::Named(name) if name == "unknown" => false,
                TypeExpr::Union(parts) => {
                    // A union value is assignable only if every arm is.
                    parts.iter().all(|part| self.type_compatible(expected, part))
                }
                _ => self.type_matches_concrete(expected, got),
            },
        }
    }

    fn type_matches_concrete(&self, expected: &TypeExpr, got: &TypeExpr) -> bool {
        match (expected, got) {
            (TypeExpr::Named(a), TypeExpr::Named(b)) if a == b => true,
            (TypeExpr::Named(name), TypeExpr::Named(got_name)) if name == "number" => {
                got_name == "int" || got_name == "float" || got_name == "number"
            }
            (TypeExpr::Named(name), TypeExpr::Named(_)) if name == "void" => {
                // void only matches null at runtime; treat null as compatible.
                matches!(got, TypeExpr::Named(n) if n == "null" || n == "void")
            }
            (TypeExpr::Named(name), TypeExpr::Named(got_name)) if name == "null" => {
                got_name == "null" || got_name == "void"
            }
            (TypeExpr::Array(inner_e), TypeExpr::Array(inner_g)) => {
                self.type_compatible(inner_e, inner_g)
            }
            (
                TypeExpr::Map {
                    key: key_e,
                    value: value_e,
                },
                TypeExpr::Map {
                    key: key_g,
                    value: value_g,
                },
            ) => self.type_compatible(key_e, key_g) && self.type_compatible(value_e, value_g),
            (TypeExpr::Tuple(parts_e), TypeExpr::Tuple(parts_g)) => {
                parts_e.len() == parts_g.len()
                    && parts_e
                        .iter()
                        .zip(parts_g.iter())
                        .all(|(e, g)| self.type_compatible(e, g))
            }
            // Named interface/blueprint/alias targets: only exact name match (above).
            // Unknown custom types: if expected is a known named type and got differs, mismatch.
            (TypeExpr::Named(name), _)
                if is_builtin_type_name(name) || self.named_types.contains(name) =>
            {
                false
            }
            // Unknown expected type name — stay silent (don't warn).
            (TypeExpr::Named(_), _) => true,
            _ => false,
        }
    }

    fn infer_expr(&self, expr: &Expr) -> Option<TypeExpr> {
        match expr {
            Expr::String(_) | Expr::Interpolated(_) => Some(TypeExpr::Named("string".into())),
            Expr::Number(_) => Some(TypeExpr::Named("int".into())),
            Expr::Float(_) => Some(TypeExpr::Named("float".into())),
            Expr::Bool(_) => Some(TypeExpr::Named("bool".into())),
            Expr::Null => Some(TypeExpr::Named("null".into())),
            Expr::Identifier(name) => self
                .lookup(name)
                .and_then(|b| b.declared.clone())
                .and_then(|ty| self.resolve_type(&ty)),
            Expr::Array(items) => {
                if items.is_empty() {
                    return None;
                }
                let mut elem_tys = Vec::new();
                for item in items {
                    match item {
                        ArrayElem::Expr(expr) => elem_tys.push(self.infer_expr(expr)?),
                        ArrayElem::Spread(expr) => match self.infer_expr(expr)? {
                            TypeExpr::Array(inner) => elem_tys.push(*inner),
                            TypeExpr::Tuple(parts) => elem_tys.extend(parts),
                            _ => return None,
                        },
                    }
                }
                if elem_tys.is_empty() {
                    return None;
                }
                let first = elem_tys[0].clone();
                if elem_tys.iter().all(|t| types_equal(t, &first)) {
                    Some(TypeExpr::Array(Box::new(first)))
                } else {
                    Some(TypeExpr::Array(Box::new(TypeExpr::Union(elem_tys))))
                }
            }
            Expr::Tuple(items) => {
                let mut parts = Vec::with_capacity(items.len());
                for item in items {
                    parts.push(self.infer_expr(item)?);
                }
                Some(TypeExpr::Tuple(parts))
            }
            Expr::UnaryNeg(inner) => match self.infer_expr(inner)? {
                TypeExpr::Named(n) if n == "int" || n == "float" || n == "number" => {
                    Some(TypeExpr::Named(n))
                }
                _ => None,
            },
            Expr::UnaryNot(_) => Some(TypeExpr::Named("bool".into())),
            Expr::Like { ty, .. } => Some(ty.clone()),
            Expr::Binary { left, op, right } => self.infer_binary(left, *op, right),
            Expr::Ternary {
                then_expr,
                else_expr,
                ..
            } => {
                let then_ty = self.infer_expr(then_expr)?;
                let else_ty = self.infer_expr(else_expr)?;
                if types_equal(&then_ty, &else_ty) {
                    Some(then_ty)
                } else {
                    Some(TypeExpr::Union(vec![then_ty, else_ty]))
                }
            }
            Expr::Lambda { .. } => Some(TypeExpr::Named("function".into())),
            Expr::Await(inner) => self.infer_expr(inner),
            Expr::Map { entries } => {
                if entries.is_empty() {
                    return Some(TypeExpr::Map {
                        key: Box::new(TypeExpr::Named("any".into())),
                        value: Box::new(TypeExpr::Named("any".into())),
                    });
                }
                let mut key_tys = Vec::with_capacity(entries.len());
                let mut value_tys = Vec::with_capacity(entries.len());
                for (key, value) in entries {
                    key_tys.push(self.infer_expr(key)?);
                    value_tys.push(self.infer_expr(value)?);
                }
                let key_ty = if key_tys.iter().all(|t| types_equal(t, &key_tys[0])) {
                    key_tys[0].clone()
                } else {
                    TypeExpr::Union(key_tys)
                };
                let value_ty = if value_tys.iter().all(|t| types_equal(t, &value_tys[0])) {
                    value_tys[0].clone()
                } else {
                    TypeExpr::Named("any".into())
                };
                Some(TypeExpr::Map {
                    key: Box::new(key_ty),
                    value: Box::new(value_ty),
                })
            }
            Expr::Object { .. }
            | Expr::Index { .. }
            | Expr::Member { .. }
            | Expr::Call { .. }
            | Expr::SuperCall { .. } => None,
        }
    }

    fn infer_binary(&self, left: &Expr, op: BinaryOp, right: &Expr) -> Option<TypeExpr> {
        match op {
            BinaryOp::EqualEqual
            | BinaryOp::BangEqual
            | BinaryOp::Greater
            | BinaryOp::GreaterEqual
            | BinaryOp::Less
            | BinaryOp::LessEqual
            | BinaryOp::In
            | BinaryOp::And
            | BinaryOp::Or => Some(TypeExpr::Named("bool".into())),
            BinaryOp::NullCoalesce => {
                let l = self.infer_expr(left)?;
                let r = self.infer_expr(right)?;
                if types_equal(&l, &r) {
                    Some(l)
                } else {
                    Some(TypeExpr::Union(vec![l, r]))
                }
            }
            BinaryOp::Add => {
                let l = self.infer_expr(left)?;
                let r = self.infer_expr(right)?;
                match (&l, &r) {
                    (TypeExpr::Named(a), TypeExpr::Named(b)) if a == "string" || b == "string" => {
                        Some(TypeExpr::Named("string".into()))
                    }
                    (TypeExpr::Named(a), TypeExpr::Named(b))
                        if is_numeric(a) && is_numeric(b) =>
                    {
                        Some(widen_numeric(a, b))
                    }
                    _ => None,
                }
            }
            BinaryOp::Sub
            | BinaryOp::Mul
            | BinaryOp::Div
            | BinaryOp::FloorDiv
            | BinaryOp::Mod
            | BinaryOp::Pow => {
                let l = self.infer_expr(left)?;
                let r = self.infer_expr(right)?;
                match (&l, &r) {
                    (TypeExpr::Named(a), TypeExpr::Named(b))
                        if is_numeric(a) && is_numeric(b) =>
                    {
                        if matches!(op, BinaryOp::Div) {
                            Some(TypeExpr::Named("float".into()))
                        } else if matches!(op, BinaryOp::FloorDiv | BinaryOp::Mod) {
                            Some(TypeExpr::Named("int".into()))
                        } else {
                            Some(widen_numeric(a, b))
                        }
                    }
                    _ => None,
                }
            }
        }
    }
}

fn is_numeric(name: &str) -> bool {
    matches!(name, "int" | "float" | "number")
}

fn widen_numeric(a: &str, b: &str) -> TypeExpr {
    if a == "float" || b == "float" {
        TypeExpr::Named("float".into())
    } else if a == "number" || b == "number" {
        TypeExpr::Named("number".into())
    } else {
        TypeExpr::Named("int".into())
    }
}

fn types_equal(a: &TypeExpr, b: &TypeExpr) -> bool {
    match (a, b) {
        (TypeExpr::Named(x), TypeExpr::Named(y)) => x == y,
        (TypeExpr::Array(x), TypeExpr::Array(y)) => types_equal(x, y),
        (
            TypeExpr::Map {
                key: key_a,
                value: value_a,
            },
            TypeExpr::Map {
                key: key_b,
                value: value_b,
            },
        ) => types_equal(key_a, key_b) && types_equal(value_a, value_b),
        (TypeExpr::Tuple(x), TypeExpr::Tuple(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(l, r)| types_equal(l, r))
        }
        (TypeExpr::Union(x), TypeExpr::Union(y)) => {
            x.len() == y.len() && x.iter().zip(y.iter()).all(|(l, r)| types_equal(l, r))
        }
        _ => false,
    }
}

// --- Hover index -----------------------------------------------------------

#[derive(Debug, Clone)]
struct VarBindingHover {
    mutable: bool,
    ty: Option<TypeExpr>,
    decl_line: usize,
    decl_column: usize,
}

#[derive(Debug, Clone)]
struct ScopeHover {
    depth: usize,
    start_line: usize,
    end_line: usize,
    bindings: HashMap<String, VarBindingHover>,
}

#[derive(Debug, Clone)]
struct InterfaceHover {
    free: bool,
    fields: Vec<(String, TypeExpr)>,
}

#[derive(Debug, Clone)]
struct FuncHover {
    params: Vec<Param>,
    return_type: Option<TypeExpr>,
}

#[derive(Debug, Default)]
struct HoverIndex {
    scopes: Vec<ScopeHover>,
    type_aliases: HashMap<String, TypeExpr>,
    interfaces: HashMap<String, InterfaceHover>,
    /// Imported interface aliases with no local field shape.
    imported_interfaces: HashSet<String>,
    /// Imported type aliases with no local expansion.
    imported_types: HashSet<String>,
    functions: HashMap<String, FuncHover>,
    named_types: HashSet<String>,
    pending_globals: HashMap<String, VarBindingHover>,
}

impl HoverIndex {
    fn build(program: &Program, tokens: &[Token], from_path: Option<&Path>) -> Self {
        let mut index = Self::default();
        // File-level types/funcs first so names resolve anywhere.
        index.collect_file_symbols(&program.statements, from_path);
        let file_end = tokens
            .iter()
            .map(|t| t.line)
            .max()
            .unwrap_or(1)
            .max(1);
        let mut bindings = HashMap::new();
        index.walk_stmts(
            &program.statements,
            0,
            1,
            file_end,
            tokens,
            &mut bindings,
        );
        bindings.extend(index.pending_globals.drain());
        index.scopes.push(ScopeHover {
            depth: 0,
            start_line: 1,
            // Global bindings remain visible through the whole file.
            end_line: usize::MAX,
            bindings,
        });
        index
    }

    fn collect_file_symbols(&mut self, stmts: &[Stmt], from_path: Option<&Path>) {
        for stmt in stmts {
            match stmt {
                Stmt::TypeAlias { name, ty, .. } => {
                    if !is_builtin_type_name(name) {
                        self.type_aliases.insert(name.clone(), ty.clone());
                        self.named_types.insert(name.clone());
                    }
                }
                Stmt::Interface {
                    name,
                    free,
                    fields,
                    ..
                } => {
                    self.interfaces.insert(
                        name.clone(),
                        InterfaceHover {
                            free: *free,
                            fields: fields.clone(),
                        },
                    );
                    self.named_types.insert(name.clone());
                }
                Stmt::Blueprint { name, .. }
                | Stmt::DataBlueprint { name, .. }
                | Stmt::Enum { name, .. } => {
                    self.named_types.insert(name.clone());
                }
                Stmt::Func {
                    name,
                    params,
                    return_type,
                    body,
                    ..
                } => {
                    self.functions.insert(
                        name.clone(),
                        FuncHover {
                            params: params.clone(),
                            return_type: return_type.clone(),
                        },
                    );
                    self.collect_file_symbols(body, from_path);
                }
                Stmt::Import {
                    kind,
                    path,
                    alias,
                    ..
                } => match kind {
                    ImportKind::Interface(exported_name) => {
                        if is_builtin_type_name(alias) {
                            continue;
                        }
                        self.named_types.insert(alias.clone());
                        if let Some(iface) =
                            load_module_interface(from_path, path, exported_name)
                        {
                            self.interfaces.insert(alias.clone(), iface);
                        } else {
                            self.imported_interfaces.insert(alias.clone());
                        }
                    }
                    ImportKind::TypeAlias(exported_name) => {
                        if is_builtin_type_name(alias) {
                            continue;
                        }
                        self.named_types.insert(alias.clone());
                        if let Some(ty) =
                            load_module_type_alias(from_path, path, exported_name)
                        {
                            self.type_aliases.insert(alias.clone(), ty);
                        } else {
                            self.imported_types.insert(alias.clone());
                        }
                    }
                    _ => {}
                },
                Stmt::If {
                    then_body,
                    elifs,
                    else_body,
                    ..
                } => {
                    self.collect_file_symbols(then_body, from_path);
                    for (_, body) in elifs {
                        self.collect_file_symbols(body, from_path);
                    }
                    if let Some(body) = else_body {
                        self.collect_file_symbols(body, from_path);
                    }
                }
                Stmt::For { body, .. } | Stmt::While { body, .. } => {
                    self.collect_file_symbols(body, from_path);
                }
                Stmt::Match {
                    arms,
                    default_body,
                    ..
                } => {
                    for arm in arms {
                        self.collect_file_symbols(&arm.body, from_path);
                    }
                    if let Some(body) = default_body {
                        self.collect_file_symbols(body, from_path);
                    }
                }
                Stmt::Try { body, catch } => {
                    self.collect_file_symbols(body, from_path);
                    if let Some(catch) = catch {
                        self.collect_file_symbols(&catch.body, from_path);
                    }
                }
                _ => {}
            }
        }
    }

    fn walk_stmts(
        &mut self,
        stmts: &[Stmt],
        depth: usize,
        scope_start: usize,
        scope_end: usize,
        tokens: &[Token],
        bindings: &mut HashMap<String, VarBindingHover>,
    ) {
        for stmt in stmts {
            self.walk_stmt(stmt, depth, scope_start, scope_end, tokens, bindings);
        }
    }

    fn walk_stmt(
        &mut self,
        stmt: &Stmt,
        depth: usize,
        scope_start: usize,
        scope_end: usize,
        tokens: &[Token],
        bindings: &mut HashMap<String, VarBindingHover>,
    ) {
        match stmt {
            Stmt::Var {
                pattern,
                mutable,
                type_annotation,
                global,
                span,
                ..
            } => {
                self.declare_pattern(
                    pattern,
                    *mutable,
                    type_annotation.clone(),
                    *global,
                    span.line,
                    span.column,
                    depth,
                    bindings,
                );
            }
            Stmt::Func {
                name,
                params,
                body,
                span,
                ..
            } => {
                // Function name is a binding in the enclosing scope.
                bindings.insert(
                    name.clone(),
                    VarBindingHover {
                        mutable: false,
                        ty: Some(TypeExpr::Named("function".into())),
                        decl_line: span.line,
                        decl_column: span.column,
                    },
                );
                let brace_end = closing_brace_line(tokens, span.line, span.column);
                let (body_start, body_end) = stmts_line_range(body)
                    .map(|(a, b)| (span.line.min(a), b.max(brace_end.unwrap_or(b))))
                    .unwrap_or((
                        span.line,
                        brace_end.unwrap_or(span.end_line.max(span.line)),
                    ));
                let mut inner = HashMap::new();
                for param in params {
                    inner.insert(
                        param.name.clone(),
                        VarBindingHover {
                            mutable: true,
                            ty: param.type_annotation.clone(),
                            decl_line: span.line,
                            decl_column: span.column,
                        },
                    );
                }
                self.walk_stmts(
                    body,
                    depth + 1,
                    body_start,
                    body_end,
                    tokens,
                    &mut inner,
                );
                self.scopes.push(ScopeHover {
                    depth: depth + 1,
                    start_line: body_start,
                    end_line: body_end.max(body_start),
                    bindings: inner,
                });
            }
            Stmt::For {
                binders, body, ..
            } => {
                let (body_start, mut body_end) =
                    stmts_line_range(body).unwrap_or((scope_start, scope_end));
                if let Some(end) = block_end_line(tokens, body_start) {
                    body_end = body_end.max(end);
                }
                let mut inner = HashMap::new();
                match binders {
                    ForBinders::Item(name) => {
                        inner.insert(
                            name.clone(),
                            VarBindingHover {
                                mutable: true,
                                ty: None,
                                decl_line: body_start,
                                decl_column: 1,
                            },
                        );
                    }
                    ForBinders::IndexItem { index, item } => {
                        inner.insert(
                            index.clone(),
                            VarBindingHover {
                                mutable: true,
                                ty: Some(TypeExpr::Named("int".into())),
                                decl_line: body_start,
                                decl_column: 1,
                            },
                        );
                        inner.insert(
                            item.clone(),
                            VarBindingHover {
                                mutable: true,
                                ty: None,
                                decl_line: body_start,
                                decl_column: 1,
                            },
                        );
                    }
                    ForBinders::Destructure(pattern) => {
                        self.declare_pattern(
                            pattern,
                            true,
                            None,
                            false,
                            body_start,
                            1,
                            depth + 1,
                            &mut inner,
                        );
                    }
                }
                self.walk_stmts(
                    body,
                    depth + 1,
                    body_start,
                    body_end,
                    tokens,
                    &mut inner,
                );
                self.scopes.push(ScopeHover {
                    depth: depth + 1,
                    start_line: body_start,
                    end_line: body_end.max(body_start),
                    bindings: inner,
                });
            }
            Stmt::While {
                index_name, body, ..
            } => {
                let (body_start, mut body_end) =
                    stmts_line_range(body).unwrap_or((scope_start, scope_end));
                if let Some(end) = block_end_line(tokens, body_start) {
                    body_end = body_end.max(end);
                }
                let mut inner = HashMap::new();
                if let Some(index) = index_name {
                    inner.insert(
                        index.clone(),
                        VarBindingHover {
                            mutable: true,
                            ty: Some(TypeExpr::Named("int".into())),
                            decl_line: body_start,
                            decl_column: 1,
                        },
                    );
                }
                self.walk_stmts(
                    body,
                    depth + 1,
                    body_start,
                    body_end,
                    tokens,
                    &mut inner,
                );
                self.scopes.push(ScopeHover {
                    depth: depth + 1,
                    start_line: body_start,
                    end_line: body_end.max(body_start),
                    bindings: inner,
                });
            }
            Stmt::If {
                then_body,
                elifs,
                else_body,
                ..
            } => {
                self.push_block_scope(then_body, depth, tokens);
                for (_, body) in elifs {
                    self.push_block_scope(body, depth, tokens);
                }
                if let Some(body) = else_body {
                    self.push_block_scope(body, depth, tokens);
                }
            }
            Stmt::Match {
                arms,
                default_body,
                ..
            } => {
                for arm in arms {
                    self.push_block_scope(&arm.body, depth, tokens);
                }
                if let Some(body) = default_body {
                    self.push_block_scope(body, depth, tokens);
                }
            }
            Stmt::Try { body, catch } => {
                self.push_block_scope(body, depth, tokens);
                if let Some(catch) = catch {
                    let (body_start, mut body_end) =
                        stmts_line_range(&catch.body).unwrap_or((scope_start, scope_end));
                    if let Some(end) = block_end_line(tokens, body_start) {
                        body_end = body_end.max(end);
                    }
                    let mut inner = HashMap::new();
                    if let Some(name) = &catch.name {
                        inner.insert(
                            name.clone(),
                            VarBindingHover {
                                mutable: true,
                                ty: None,
                                decl_line: body_start,
                                decl_column: 1,
                            },
                        );
                    }
                    self.walk_stmts(
                        &catch.body,
                        depth + 1,
                        body_start,
                        body_end,
                        tokens,
                        &mut inner,
                    );
                    self.scopes.push(ScopeHover {
                        depth: depth + 1,
                        start_line: body_start,
                        end_line: body_end.max(body_start),
                        bindings: inner,
                    });
                }
            }
            Stmt::Expr(Expr::Lambda { params, body, .. }) => {
                let (body_start, mut body_end) =
                    stmts_line_range(body).unwrap_or((scope_start, scope_end));
                if let Some(end) = block_end_line(tokens, body_start) {
                    body_end = body_end.max(end);
                }
                let mut inner = HashMap::new();
                for param in params {
                    inner.insert(
                        param.name.clone(),
                        VarBindingHover {
                            mutable: true,
                            ty: param.type_annotation.clone(),
                            decl_line: body_start,
                            decl_column: 1,
                        },
                    );
                }
                self.walk_stmts(
                    body,
                    depth + 1,
                    body_start,
                    body_end,
                    tokens,
                    &mut inner,
                );
                self.scopes.push(ScopeHover {
                    depth: depth + 1,
                    start_line: body_start,
                    end_line: body_end.max(body_start),
                    bindings: inner,
                });
            }
            _ => {}
        }
    }

    fn push_block_scope(&mut self, body: &[Stmt], depth: usize, tokens: &[Token]) {
        let Some((body_start, mut body_end)) = stmts_line_range(body) else {
            // Body may be empty of spanned stmts; still open a scope through the brace.
            if let Some(end) = block_end_line(tokens, 1) {
                let _ = end;
            }
            return;
        };
        if let Some(end) = block_end_line(tokens, body_start) {
            body_end = body_end.max(end);
        }
        let mut inner = HashMap::new();
        self.walk_stmts(
            body,
            depth + 1,
            body_start,
            body_end,
            tokens,
            &mut inner,
        );
        self.scopes.push(ScopeHover {
            depth: depth + 1,
            start_line: body_start,
            end_line: body_end.max(body_start),
            bindings: inner,
        });
    }

    fn declare_pattern(
        &mut self,
        pattern: &BindingPattern,
        mutable: bool,
        declared: Option<TypeExpr>,
        global: bool,
        decl_line: usize,
        decl_column: usize,
        depth: usize,
        bindings: &mut HashMap<String, VarBindingHover>,
    ) {
        match pattern {
            BindingPattern::Name(name) => {
                let binding = VarBindingHover {
                    mutable,
                    ty: declared,
                    decl_line,
                    decl_column,
                };
                if global {
                    self.pending_globals.insert(name.clone(), binding);
                } else {
                    bindings.insert(name.clone(), binding);
                }
                let _ = depth;
            }
            BindingPattern::Tuple(parts) => {
                for part in parts {
                    self.declare_pattern(
                        part,
                        mutable,
                        None,
                        global,
                        decl_line,
                        decl_column,
                        depth,
                        bindings,
                    );
                }
            }
            BindingPattern::Object(fields) => {
                for (_, part) in fields {
                    self.declare_pattern(
                        part,
                        mutable,
                        None,
                        global,
                        decl_line,
                        decl_column,
                        depth,
                        bindings,
                    );
                }
            }
        }
    }

    fn lookup(&self, name: &str, line: usize, column: usize) -> Option<String> {
        // Innermost variable / param binding visible at this position.
        let mut best: Option<(&VarBindingHover, usize)> = None;
        for scope in &self.scopes {
            if line < scope.start_line || line > scope.end_line {
                continue;
            }
            if let Some(binding) = scope.bindings.get(name) {
                if pos_before(line, column, binding.decl_line, binding.decl_column) {
                    continue;
                }
                if best.is_none_or(|(_, depth)| scope.depth >= depth) {
                    best = Some((binding, scope.depth));
                }
            }
        }
        if let Some((binding, _)) = best {
            // Prefer rich func hover when the binding is a function.
            if let Some(func) = self.functions.get(name) {
                return Some(format_func_hover(name, func));
            }
            let keyword = if binding.mutable { "var" } else { "const" };
            let ty = match &binding.ty {
                Some(TypeExpr::Named(named)) => {
                    if let Some(aliased) = self.type_aliases.get(named) {
                        format!("{named} (= {})", format_type(aliased))
                    } else if let Some(iface) = self.interfaces.get(named) {
                        let kind = if iface.free {
                            "interface free"
                        } else {
                            "interface"
                        };
                        format!("{named} ({kind})")
                    } else {
                        named.clone()
                    }
                }
                Some(ty) => format_type(ty),
                None => "any".into(),
            };
            return Some(format!("({keyword}) {name}: {ty}"));
        }

        if let Some(func) = self.functions.get(name) {
            return Some(format_func_hover(name, func));
        }
        if let Some(iface) = self.interfaces.get(name) {
            return Some(format_interface_hover(name, iface));
        }
        if let Some(ty) = self.type_aliases.get(name) {
            return Some(format!("(type) {name} = {}", format_type(ty)));
        }
        if self.imported_interfaces.contains(name) {
            return Some(format!("(interface) {name}"));
        }
        if self.imported_types.contains(name) {
            return Some(format!("(type) {name}"));
        }
        if is_builtin_type_name(name) {
            return Some(format!("(builtin) {name}"));
        }
        if self.named_types.contains(name) {
            return Some(format!("(type) {name}"));
        }
        None
    }
}

fn format_func_hover(name: &str, func: &FuncHover) -> String {
    let params = func
        .params
        .iter()
        .map(|p| {
            let mut s = p.name.clone();
            if p.variadic {
                s.push('*');
            } else if p.optional {
                s.push('?');
            }
            if let Some(ty) = &p.type_annotation {
                s.push_str(": ");
                s.push_str(&format_type(ty));
            }
            s
        })
        .collect::<Vec<_>>()
        .join(", ");
    match &func.return_type {
        Some(ret) => format!("(func) {name}({params}) -> {}", format_type(ret)),
        None => format!("(func) {name}({params})"),
    }
}

fn format_interface_hover(name: &str, iface: &InterfaceHover) -> String {
    let mut lines = Vec::new();
    if iface.free {
        lines.push(format!("(interface free) {name}"));
    } else {
        lines.push(format!("(interface) {name}"));
    }
    for (field, ty) in &iface.fields {
        lines.push(format!("  {field}: {}", format_type(ty)));
    }
    lines.join("\n")
}

fn pos_before(line: usize, column: usize, other_line: usize, other_column: usize) -> bool {
    line < other_line || (line == other_line && column < other_column)
}

fn load_module_program(from_path: Option<&Path>, import_path: &str) -> Option<Program> {
    let from = from_path?;
    let resolved = resolve_hover_import_path(from, import_path)?;
    let source = fs::read_to_string(resolved).ok()?;
    let tokens = Lexer::new(&source).tokenize().ok()?;
    Parser::new(tokens).parse().ok()
}

fn load_module_type_alias(
    from_path: Option<&Path>,
    import_path: &str,
    exported_name: &str,
) -> Option<TypeExpr> {
    let program = load_module_program(from_path, import_path)?;
    find_type_alias_in_stmts(&program.statements, exported_name)
}

fn load_module_interface(
    from_path: Option<&Path>,
    import_path: &str,
    exported_name: &str,
) -> Option<InterfaceHover> {
    let program = load_module_program(from_path, import_path)?;
    find_interface_in_stmts(&program.statements, exported_name)
}

fn find_type_alias_in_stmts(stmts: &[Stmt], name: &str) -> Option<TypeExpr> {
    for stmt in stmts {
        match stmt {
            Stmt::TypeAlias {
                name: alias_name,
                ty,
                ..
            } if alias_name == name => return Some(ty.clone()),
            Stmt::Func { body, .. }
            | Stmt::For { body, .. }
            | Stmt::While { body, .. } => {
                if let Some(ty) = find_type_alias_in_stmts(body, name) {
                    return Some(ty);
                }
            }
            Stmt::If {
                then_body,
                elifs,
                else_body,
                ..
            } => {
                if let Some(ty) = find_type_alias_in_stmts(then_body, name) {
                    return Some(ty);
                }
                for (_, body) in elifs {
                    if let Some(ty) = find_type_alias_in_stmts(body, name) {
                        return Some(ty);
                    }
                }
                if let Some(body) = else_body {
                    if let Some(ty) = find_type_alias_in_stmts(body, name) {
                        return Some(ty);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn find_interface_in_stmts(stmts: &[Stmt], name: &str) -> Option<InterfaceHover> {
    for stmt in stmts {
        match stmt {
            Stmt::Interface {
                name: iface_name,
                free,
                fields,
                ..
            } if iface_name == name => {
                return Some(InterfaceHover {
                    free: *free,
                    fields: fields.clone(),
                });
            }
            Stmt::Func { body, .. }
            | Stmt::For { body, .. }
            | Stmt::While { body, .. } => {
                if let Some(iface) = find_interface_in_stmts(body, name) {
                    return Some(iface);
                }
            }
            Stmt::If {
                then_body,
                elifs,
                else_body,
                ..
            } => {
                if let Some(iface) = find_interface_in_stmts(then_body, name) {
                    return Some(iface);
                }
                for (_, body) in elifs {
                    if let Some(iface) = find_interface_in_stmts(body, name) {
                        return Some(iface);
                    }
                }
                if let Some(body) = else_body {
                    if let Some(iface) = find_interface_in_stmts(body, name) {
                        return Some(iface);
                    }
                }
            }
            _ => {}
        }
    }
    None
}

fn resolve_hover_import_path(from_file: &Path, import_path: &str) -> Option<PathBuf> {
    let mut path = PathBuf::from(import_path);
    if path.extension().is_none() {
        path.set_extension("vnt");
    }
    let full = if path.is_absolute() {
        path
    } else {
        let base = from_file.parent().filter(|p| !p.as_os_str().is_empty())?;
        base.join(path)
    };
    full.canonicalize().ok()
}

/// Line of the `}` that closes the first `{` at or after `(line, column)`.
fn closing_brace_line(tokens: &[Token], line: usize, column: usize) -> Option<usize> {
    let start = tokens.iter().position(|t| {
        t.line > line || (t.line == line && t.column >= column)
    })?;
    let mut depth = 0i32;
    let mut seen_open = false;
    for tok in &tokens[start..] {
        match tok.kind {
            TokenKind::LeftBrace => {
                depth += 1;
                seen_open = true;
            }
            TokenKind::RightBrace => {
                if !seen_open {
                    continue;
                }
                depth -= 1;
                if depth == 0 {
                    return Some(tok.line);
                }
            }
            _ => {}
        }
    }
    None
}

/// Closing brace line for a block that contains `approx_line` (first `{` on or before it).
fn block_end_line(tokens: &[Token], approx_line: usize) -> Option<usize> {
    // Find the nearest `{` at or before approx_line, then its matching `}`.
    let open_idx = tokens.iter().rposition(|t| {
        matches!(t.kind, TokenKind::LeftBrace) && t.line <= approx_line
    })?;
    let open = &tokens[open_idx];
    closing_brace_line(tokens, open.line, open.column)
}

fn stmts_line_range(stmts: &[Stmt]) -> Option<(usize, usize)> {
    let mut min = usize::MAX;
    let mut max = 0usize;
    for stmt in stmts {
        if let Some((a, b)) = stmt_line_range(stmt) {
            min = min.min(a);
            max = max.max(b);
        }
    }
    if min == usize::MAX {
        None
    } else {
        Some((min, max))
    }
}

fn stmt_line_range(stmt: &Stmt) -> Option<(usize, usize)> {
    match stmt {
        Stmt::Var { span, .. }
        | Stmt::Assign { span, .. }
        | Stmt::GlobalModify { span, .. }
        | Stmt::Func { span, .. } => Some((span.line, span.end_line.max(span.line))),
        Stmt::Throw(expr) => expr_line_hint(expr),
        Stmt::Return { value, span } => Some((
            span.line,
            value
                .as_ref()
                .and_then(expr_line_hint)
                .map(|(_, end)| end)
                .unwrap_or(span.end_line.max(span.line)),
        )),
        Stmt::Expr(expr) => expr_line_hint(expr),
        Stmt::If {
            then_body,
            elifs,
            else_body,
            ..
        } => {
            let mut ranges = vec![stmts_line_range(then_body)];
            for (_, body) in elifs {
                ranges.push(stmts_line_range(body));
            }
            if let Some(body) = else_body {
                ranges.push(stmts_line_range(body));
            }
            merge_ranges(ranges)
        }
        Stmt::For { body, .. } | Stmt::While { body, .. } => stmts_line_range(body),
        Stmt::Match {
            arms,
            default_body,
            ..
        } => {
            let mut ranges: Vec<Option<(usize, usize)>> =
                arms.iter().map(|a| stmts_line_range(&a.body)).collect();
            if let Some(body) = default_body {
                ranges.push(stmts_line_range(body));
            }
            merge_ranges(ranges)
        }
        Stmt::Try { body, catch } => {
            let mut ranges = vec![stmts_line_range(body)];
            if let Some(catch) = catch {
                ranges.push(stmts_line_range(&catch.body));
            }
            merge_ranges(ranges)
        }
        Stmt::TypeAlias { .. }
        | Stmt::Interface { .. }
        | Stmt::Blueprint { .. }
        | Stmt::DataBlueprint { .. }
        | Stmt::Enum { .. }
        | Stmt::Import { .. }
        | Stmt::ExportStar(_)
        | Stmt::ExportName(_)
        | Stmt::BuiltinDecl { .. }
        | Stmt::Read { .. }
        | Stmt::Break
        | Stmt::Continue => None,
    }
}

fn merge_ranges(ranges: Vec<Option<(usize, usize)>>) -> Option<(usize, usize)> {
    let mut min = usize::MAX;
    let mut max = 0usize;
    for range in ranges.into_iter().flatten() {
        min = min.min(range.0);
        max = max.max(range.1);
    }
    if min == usize::MAX {
        None
    } else {
        Some((min, max))
    }
}

fn expr_line_hint(_expr: &Expr) -> Option<(usize, usize)> {
    // Expressions mostly lack spans; omit rather than guess wrong lines.
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn diags(source: &str) -> Vec<Diagnostic> {
        check_source(source, None)
    }

    fn warnings(source: &str) -> Vec<Diagnostic> {
        diags(source)
            .into_iter()
            .filter(|d| d.severity == Severity::Warning)
            .collect()
    }

    #[test]
    fn annotated_reassignment_mismatch() {
        let w = warnings(
            r#"
var x: string = "hello"
x = 1
"#,
        );
        assert_eq!(w.len(), 1);
        assert!(w[0].message.contains("type mismatch for `x`"));
        assert!(w[0].message.contains("expected `string`"));
        assert!(w[0].message.contains("got `int`"));
        assert_eq!(w[0].span.line, 3);
    }

    #[test]
    fn interpolated_string_types_as_string() {
        let w = warnings(
            r#"
var name = "Ada"
var x: string = f"Hello, {name}!"
x = "ok"
"#,
        );
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn annotated_initializer_mismatch() {
        let w = warnings(r#"var x: string = 42"#);
        assert_eq!(w.len(), 1);
        assert!(w[0].message.contains("expected `string`"));
        assert!(w[0].message.contains("got `int`"));
    }

    #[test]
    fn union_assign_ok() {
        let w = warnings(
            r#"
type Id = string | number | null
var a: Id = "hello"
a = 42
a = null
"#,
        );
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn unannotated_reassignment_silent() {
        let w = warnings(
            r#"
var x = "hello"
x = 1
"#,
        );
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn parse_error_diagnostic() {
        let d = diags("var =");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].severity, Severity::Error);
    }

    #[test]
    fn await_outside_async_errors() {
        let d = diags(
            r#"
func sync() {
  return await 1
}
"#,
        );
        assert!(
            d.iter().any(|x| {
                x.severity == Severity::Error && x.message.contains("`await` is only allowed")
            }),
            "{d:?}"
        );
    }

    #[test]
    fn await_in_async_and_toplevel_ok() {
        let d = diags(
            r#"
async func f() {
  return await 1
}
var x = await f()
"#,
        );
        assert!(
            !d.iter().any(|x| x.message.contains("`await` is only allowed")),
            "{d:?}"
        );
    }

    #[test]
    fn matching_assign_ok() {
        let w = warnings(
            r#"
var x: string = "a"
x = "b"
"#,
        );
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn number_accepts_int() {
        let w = warnings(r#"var n: number = 1"#);
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn float_rejects_int() {
        let w = warnings(r#"var f: float = 1"#);
        assert_eq!(w.len(), 1);
        assert!(w[0].message.contains("expected `float`"));
    }

    fn hover(source: &str, line: usize, column: usize) -> Option<String> {
        hover_at(source, line, column, None).map(|h| h.contents)
    }

    #[test]
    fn hover_annotated_var() {
        let source = "var x: int = 1\nprint(x)\n";
        // column of `x` in `print(x)` — "print(x)" starts at col 1, x at col 7
        assert_eq!(hover(source, 2, 7).as_deref(), Some("(var) x: int"));
    }

    #[test]
    fn hover_const_and_unannotated() {
        let source = "const ok = 2\nvar y = 3\nprint(ok, y)\n";
        assert_eq!(hover(source, 3, 7).as_deref(), Some("(const) ok: any"));
        assert_eq!(hover(source, 3, 11).as_deref(), Some("(var) y: any"));
    }

    #[test]
    fn hover_type_alias() {
        let source = "type Id = string | int\nvar a: Id = 1\n";
        // `Id` in the type alias name
        assert_eq!(
            hover(source, 1, 6).as_deref(),
            Some("(type) Id = string | int")
        );
        // `Id` in the annotation
        assert_eq!(
            hover(source, 2, 8).as_deref(),
            Some("(type) Id = string | int")
        );
    }

    #[test]
    fn hover_interface() {
        let source = "interface Point {\n  x: int\n  y: int\n}\nvar p: Point = { x: 1, y: 2 }\n";
        let text = hover(source, 5, 8).expect("hover Point");
        assert!(text.contains("(interface) Point"), "{text}");
        assert!(text.contains("x: int"), "{text}");
        assert!(text.contains("y: int"), "{text}");
    }

    #[test]
    fn hover_func_and_param() {
        let source = "func add(a: int, b: int) -> int {\n  return a + b\n}\nprint(add(1, 2))\n";
        assert_eq!(
            hover(source, 4, 7).as_deref(),
            Some("(func) add(a: int, b: int) -> int")
        );
        // `a` inside the function body
        assert_eq!(hover(source, 2, 10).as_deref(), Some("(var) a: int"));
    }

    #[test]
    fn hover_builtin_and_miss() {
        let source = "var s: string = \"hi\"\nprint(nope)\n";
        assert_eq!(hover(source, 1, 8).as_deref(), Some("(builtin) string"));
        assert_eq!(hover(source, 2, 7), None);
        assert_eq!(hover(source, 1, 1), None); // `var` keyword token is not Identifier in hover path for "var" - actually Identifier wouldn't match keyword. Position on `v` of var - lexer makes keyword. None.
    }

    #[test]
    fn hover_imported_interface_name() {
        let source = "import i:Point from \"geo\"\nvar p: Point = { x: 1, y: 2 }\n";
        // Without --from / from_path, imported types stay name-only.
        assert_eq!(hover(source, 2, 8).as_deref(), Some("(interface) Point"));
    }

    #[test]
    fn return_type_mismatch_warns() {
        let w = warnings(
            r#"
func x(y: int) -> int {
  return "e"
}
"#,
        );
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].message
                .contains("return type mismatch for `x`: expected `int`, got `string`"),
            "{w:?}"
        );
    }

    #[test]
    fn return_type_match_ok() {
        let w = warnings(
            r#"
func x(y: int) -> int {
  return y
}
"#,
        );
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn like_conversion_satisfies_return_type() {
        let w = warnings(
            r#"
func as_string(n: int) -> string {
  return n like string
}
func as_int(s: string) -> int {
  return s like int
}
"#,
        );
        assert!(w.is_empty(), "{w:?}");
    }

    #[test]
    fn imported_type_alias_accepts_union_arms() {
        let dir = std::env::temp_dir().join(format!("vanta_check_import_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("lib.vnt"), "export type Id = string | int\n").unwrap();
        let main_path = dir.join("main.vnt");
        let source = r#"
import t:Id from "lib" as Ident
var id: Ident = "ada"
id = 42
"#;
        std::fs::write(&main_path, source).unwrap();
        let w = check_source(source, Some(&main_path))
            .into_iter()
            .filter(|d| d.severity == Severity::Warning)
            .collect::<Vec<_>>();
        assert!(w.is_empty(), "{w:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hover_resolves_imported_type_alias_from_file() {
        let dir = std::env::temp_dir().join(format!("vanta_hover_import_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("lib.vnt"),
            "export type Id = string | int\nexport interface Point {\n  x: int\n  y: int\n}\n",
        )
        .unwrap();
        let main_path = dir.join("main.vnt");
        let source = "import t:Id from \"lib\" as Ident\nimport i:Point from \"lib\"\nvar id: Ident = \"ada\"\nvar p: Point = { x: 1, y: 2 }\n";
        std::fs::write(&main_path, source).unwrap();

        let ident = hover_at(source, 3, 9, Some(&main_path)).map(|h| h.contents);
        assert_eq!(ident.as_deref(), Some("(type) Ident = string | int"));

        let point = hover_at(source, 4, 8, Some(&main_path)).map(|h| h.contents);
        let point = point.expect("Point hover");
        assert!(point.contains("(interface) Point"), "{point}");
        assert!(point.contains("x: int"), "{point}");

        let id_var = hover_at(source, 3, 5, Some(&main_path)).map(|h| h.contents);
        assert_eq!(
            id_var.as_deref(),
            Some("(var) id: Ident (= string | int)")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
