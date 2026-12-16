use crate::ast::{
    AssignOp, AssignTarget, BinaryOp, Expr, Program, Span, Stmt, TypeExpr,
};
use crate::error::VantaError;
use crate::lexer::Lexer;
use crate::parser::Parser;
use std::collections::{HashMap, HashSet};
use std::path::Path;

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
pub fn check_source(source: &str, _path: Option<&Path>) -> Vec<Diagnostic> {
    let tokens = match Lexer::new(source).tokenize() {
        Ok(t) => t,
        Err(err) => return vec![Diagnostic::from_vanta_error(&err)],
    };
    let program = match Parser::new(tokens).parse() {
        Ok(p) => p,
        Err(err) => return vec![Diagnostic::from_vanta_error(&err)],
    };
    check_program(&program)
}

pub fn check_program(program: &Program) -> Vec<Diagnostic> {
    let mut checker = Checker::new();
    checker.check_stmts(&program.statements);
    checker.diagnostics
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
}

impl Checker {
    fn new() -> Self {
        Self {
            scopes: vec![HashMap::new()],
            type_aliases: HashMap::new(),
            named_types: HashSet::new(),
            diagnostics: Vec::new(),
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
            Stmt::TypeAlias { name, ty } => {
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
            Stmt::Var {
                name,
                type_annotation,
                initializer,
                global,
                span,
                ..
            } => {
                if let Some(expected) = type_annotation {
                    if let Some(got) = self.infer_expr(initializer) {
                        self.check_assignability(name, expected, &got, *span);
                    }
                }
                if *global {
                    self.declare_global(name.clone(), type_annotation.clone());
                } else {
                    self.declare(name.clone(), type_annotation.clone());
                }
            }
            Stmt::Assign {
                target,
                op,
                value,
                span,
            } => {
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
                body,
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
                self.check_stmts(body);
                self.pop_scope();
            }
            Stmt::For {
                index_name,
                item_name,
                body,
                ..
            } => {
                self.push_scope();
                if let Some(index) = index_name {
                    self.declare(index.clone(), Some(TypeExpr::Named("int".into())));
                }
                self.declare(item_name.clone(), None);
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
                return_type: _,
                body,
            }) => {
                self.push_scope();
                for param in params {
                    self.declare(param.name.clone(), param.type_annotation.clone());
                }
                self.check_stmts(body);
                self.pop_scope();
            }
            Stmt::Expr(_)
            | Stmt::Break
            | Stmt::Continue
            | Stmt::Return(_)
            | Stmt::Throw(_)
            | Stmt::ExportStar(_)
            | Stmt::ExportName(_)
            | Stmt::Import { .. }
            | Stmt::BuiltinDecl { .. }
            | Stmt::Read { .. } => {}
        }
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
                let mut elem_tys = Vec::with_capacity(items.len());
                for item in items {
                    elem_tys.push(self.infer_expr(item)?);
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
}
