use crate::ast::{
    AssignOp, AssignTarget, BinaryOp, CasePattern, ExportStarKind, Expr, ImportKind, MatchArm,
    Param, Program, Stmt, TryCatch, TypeExpr,
};
use crate::error::{Result, VantaError};
use crate::lexer::Lexer;
use crate::parser::Parser;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    String(String),
    Number(i64),
    Float(f64),
    Bool(bool),
    Array(Vec<Value>),
    Tuple(Vec<Value>),
    Object {
        fields: HashMap<String, Value>,
        interface_name: Option<String>,
    },
    Module(String),
    Function(Rc<FunctionObject>),
    Null,
}

#[derive(Debug, Clone, PartialEq)]
pub struct FunctionObject {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<TypeExpr>,
    pub body: Vec<Stmt>,
}

#[derive(Debug, Clone)]
struct InterfaceDef {
    free: bool,
    fields: Vec<(String, TypeExpr)>,
}

impl Value {
    pub(crate) fn display(&self) -> String {
        match self {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Float(n) => format_float(*n),
            Value::Bool(true) => "True".to_string(),
            Value::Bool(false) => "False".to_string(),
            Value::Array(items) => {
                let inner = items
                    .iter()
                    .map(Value::display)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("[{inner}]")
            }
            Value::Tuple(items) => {
                let inner = items
                    .iter()
                    .map(Value::display)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({inner})")
            }
            Value::Object { fields, .. } => {
                let mut keys: Vec<_> = fields.keys().cloned().collect();
                keys.sort();
                let inner = keys
                    .iter()
                    .map(|k| format!("{k}: {}", fields.get(k).unwrap().display()))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{{{inner}}}")
            }
            Value::Module(path) => format!("<module {path}>"),
            Value::Function(f) => format!("<function {}>", f.name),
            Value::Null => "null".to_string(),
        }
    }

    pub(crate) fn type_name(&self) -> String {
        match self {
            Value::String(_) => "string".to_string(),
            Value::Number(_) => "int".to_string(),
            Value::Float(_) => "float".to_string(),
            Value::Bool(_) => "bool".to_string(),
            Value::Array(items) => {
                if let Some(first) = items.first() {
                    format!("{}[]", first.type_name())
                } else {
                    "any[]".to_string()
                }
            }
            Value::Tuple(items) => {
                let inner = items
                    .iter()
                    .map(Value::type_name)
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({inner})")
            }
            Value::Object {
                fields,
                interface_name,
            } => {
                if let Some(name) = interface_name {
                    name.clone()
                } else {
                    let mut keys: Vec<_> = fields.keys().cloned().collect();
                    keys.sort();
                    format!("{{{}}}", keys.join(", "))
                }
            }
            Value::Module(_) => "module".to_string(),
            Value::Function(_) => "function".to_string(),
            Value::Null => "null".to_string(),
        }
    }

    fn as_bool(&self) -> Result<bool> {
        match self {
            Value::Bool(b) => Ok(*b),
            other => Err(VantaError::new(
                format!("expected `bool` condition, got `{}`", other.type_name()),
                1,
                1,
            )),
        }
    }
}

#[derive(Debug, Clone)]
struct Binding {
    value: Value,
    mutable: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportFilter {
    None,
    All,
    Funcs,
    Vars,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModuleStatus {
    Loading,
    Ready,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NativeModule {
    Random,
    Math,
    Time,
    Json,
    Fetch,
    Test,
    Gui,
    Chess,
    Graph,
    Rest,
    Sqlite,
    Fs,
    Stats,
}

#[derive(Debug, Clone)]
struct ModuleData {
    functions: HashMap<String, Rc<FunctionObject>>,
    globals: HashMap<String, Binding>,
    export_filter: ExportFilter,
    explicit_exports: HashSet<String>,
    status: ModuleStatus,
    native: Option<NativeModule>,
}

impl ModuleData {
    fn loading() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: HashSet::new(),
            status: ModuleStatus::Loading,
            native: None,
        }
    }

    fn native_random() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_random::random_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Random),
        }
    }

    fn native_math() -> Self {
        let constants = crate::stdlib_math::math_constant_globals();
        let mut globals = HashMap::new();
        for (name, value) in constants {
            globals.insert(
                name,
                Binding {
                    value,
                    mutable: false,
                },
            );
        }
        Self {
            functions: HashMap::new(),
            globals,
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_math::math_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Math),
        }
    }

    fn native_time() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_time::time_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Time),
        }
    }

    fn native_json() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_json::json_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Json),
        }
    }

    fn native_fetch() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_fetch::fetch_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Fetch),
        }
    }

    fn native_test() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_test::test_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Test),
        }
    }

    fn native_gui() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_gui::gui_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Gui),
        }
    }

    fn native_chess() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_chess::chess_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Chess),
        }
    }

    fn native_graph() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_graph::graph_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Graph),
        }
    }

    fn native_rest() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_rest::rest_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Rest),
        }
    }

    fn native_sqlite() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_sqlite::sqlite_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Sqlite),
        }
    }

    fn native_fs() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_fs::fs_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Fs),
        }
    }

    fn native_stats() -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: crate::stdlib_stats::stats_export_set(),
            status: ModuleStatus::Ready,
            native: Some(NativeModule::Stats),
        }
    }
}

#[derive(Debug, Default)]
struct ModuleCache {
    modules: HashMap<String, ModuleData>,
}

#[derive(Debug, Clone, PartialEq)]
enum Flow {
    None,
    Break,
    Continue,
    Return(Value),
}

type ExecResult = std::result::Result<Flow, VantaError>;

pub struct Interpreter<W: Write> {
    out: Rc<RefCell<W>>,
    input: Rc<RefCell<Box<dyn BufRead>>>,
    functions: HashMap<String, Rc<FunctionObject>>,
    globals: HashMap<String, Binding>,
    locals: HashMap<String, Binding>,
    interfaces: HashMap<String, InterfaceDef>,
    rng: Rc<RefCell<crate::stdlib_random::Rng>>,
    function_depth: usize,
    loop_depth: usize,
    file_path: PathBuf,
    module_key: String,
    modules: Rc<RefCell<ModuleCache>>,
    export_filter: ExportFilter,
    explicit_exports: HashSet<String>,
}

impl Interpreter<io::Stdout> {
    pub fn new() -> Self {
        Self::with_writer_and_path(io::stdout(), PathBuf::from("<memory>"))
    }
}

impl Default for Interpreter<io::Stdout> {
    fn default() -> Self {
        Self::new()
    }
}

impl<W: Write> Interpreter<W> {
    pub fn with_writer(out: W) -> Self {
        Self::with_writer_and_path(out, PathBuf::from("<memory>"))
    }

    pub fn with_writer_and_path(out: W, file_path: PathBuf) -> Self {
        Self::with_io_and_path(out, default_stdin(), file_path)
    }

    pub fn with_io<R: BufRead + 'static>(out: W, input: R) -> Self {
        Self::with_io_and_path(out, input, PathBuf::from("<memory>"))
    }

    pub fn with_io_and_path<R: BufRead + 'static>(out: W, input: R, file_path: PathBuf) -> Self {
        let file_path = file_path.canonicalize().unwrap_or(file_path);
        let module_key = module_key_for(&file_path);
        let mut interp = Self {
            out: Rc::new(RefCell::new(out)),
            input: Rc::new(RefCell::new(Box::new(input) as Box<dyn BufRead>)),
            functions: HashMap::new(),
            globals: HashMap::new(),
            locals: HashMap::new(),
            interfaces: HashMap::new(),
            rng: Rc::new(RefCell::new(crate::stdlib_random::Rng::default())),
            function_depth: 0,
            loop_depth: 0,
            file_path,
            module_key,
            modules: Rc::new(RefCell::new(ModuleCache::default())),
            export_filter: ExportFilter::None,
            explicit_exports: HashSet::new(),
        };
        // Entry script — same idiom as Python's `if __name__ == "__main__"`.
        interp.set_name("__main__");
        interp
    }

    fn set_name(&mut self, name: &str) {
        self.globals.insert(
            "__name__".to_string(),
            Binding {
                value: Value::String(name.to_string()),
                mutable: false,
            },
        );
    }

    pub fn interpret(&mut self, program: &Program) -> Result<()> {
        {
            let mut cache = self.modules.borrow_mut();
            cache
                .modules
                .entry(self.module_key.clone())
                .or_insert_with(ModuleData::loading);
        }

        for stmt in &program.statements {
            match self.exec_stmt(stmt)? {
                Flow::None => {}
                Flow::Break => {
                    return Err(VantaError::new("`break` outside of loop", 1, 1));
                }
                Flow::Continue => {
                    return Err(VantaError::new("`continue` outside of loop", 1, 1));
                }
                Flow::Return(_) => {
                    return Err(VantaError::new("`return` outside of function", 1, 1));
                }
            }
        }

        self.finalize_module();
        Ok(())
    }

    fn finalize_module(&mut self) {
        let mut cache = self.modules.borrow_mut();
        let module = cache
            .modules
            .entry(self.module_key.clone())
            .or_insert_with(ModuleData::loading);
        module.functions = self.functions.clone();
        module.globals = self.globals.clone();
        module.export_filter = self.export_filter;
        module.explicit_exports = self.explicit_exports.clone();
        module.status = ModuleStatus::Ready;
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> ExecResult {
        match stmt {
            Stmt::Expr(expr) => {
                self.eval_expr(expr)?;
                Ok(Flow::None)
            }
            Stmt::Var {
                name,
                mutable,
                type_annotation,
                initializer,
                exported,
            } => {
                let mut value = self.eval_expr(initializer)?;
                if let Some(expected) = type_annotation {
                    value = self.coerce_to_type(name, expected, value)?;
                }
                self.declare(name.clone(), value, *mutable)?;
                if *exported {
                    self.explicit_exports.insert(name.clone());
                }
                Ok(Flow::None)
            }
            Stmt::Assign { target, op, value } => {
                let rhs = self.eval_expr(value)?;
                let evaluated = match op {
                    AssignOp::Assign => rhs,
                    other => {
                        let current = self.eval_assign_target(target)?;
                        let binary_op = match other {
                            AssignOp::Add => BinaryOp::Add,
                            AssignOp::Sub => BinaryOp::Sub,
                            AssignOp::Mul => BinaryOp::Mul,
                            AssignOp::Div => BinaryOp::Div,
                            AssignOp::Assign => unreachable!(),
                        };
                        eval_binary(binary_op, &current, &rhs)?
                    }
                };
                self.assign_to_target(target, evaluated)?;
                Ok(Flow::None)
            }
            Stmt::Interface { name, free, fields } => {
                if self.interfaces.contains_key(name) {
                    return Err(VantaError::new(
                        format!("interface `{name}` is already defined"),
                        1,
                        1,
                    ));
                }
                if matches!(
                    name.as_str(),
                    "string" | "int" | "float" | "number" | "bool" | "null" | "any" | "function"
                ) {
                    return Err(VantaError::new(
                        format!("cannot redefine builtin type `{name}` as interface"),
                        1,
                        1,
                    ));
                }
                self.interfaces.insert(
                    name.clone(),
                    InterfaceDef {
                        free: *free,
                        fields: fields.clone(),
                    },
                );
                Ok(Flow::None)
            }
            Stmt::For {
                index_name,
                item_name,
                iterable,
                body,
            } => self.exec_for(index_name.as_deref(), item_name, iterable, body),
            Stmt::While {
                condition,
                index_name,
                body,
            } => self.exec_while(condition, index_name.as_deref(), body),
            Stmt::If {
                condition,
                then_body,
                elifs,
                else_body,
            } => self.exec_if(condition, then_body, elifs, else_body.as_ref()),
            Stmt::Match {
                first,
                scrutinees,
                arms,
                default_body,
            } => self.exec_match(*first, scrutinees, arms, default_body.as_ref()),
            Stmt::Try { body, catch } => self.exec_try(body, catch.as_ref()),
            Stmt::Break => {
                if self.loop_depth == 0 {
                    return Err(VantaError::new("`break` outside of loop", 1, 1));
                }
                Ok(Flow::Break)
            }
            Stmt::Continue => {
                if self.loop_depth == 0 {
                    return Err(VantaError::new("`continue` outside of loop", 1, 1));
                }
                Ok(Flow::Continue)
            }
            Stmt::Return(value) => {
                if self.function_depth == 0 {
                    return Err(VantaError::new("`return` outside of function", 1, 1));
                }
                let returned = match value {
                    Some(expr) => self.eval_expr(expr)?,
                    None => Value::Null,
                };
                Ok(Flow::Return(returned))
            }
            Stmt::Throw(expr) => {
                let value = self.eval_expr(expr)?;
                Err(value_to_error(&value))
            }
            Stmt::Func {
                name,
                params,
                return_type,
                body,
                exported,
            } => {
                if is_builtin_name(name) {
                    return Err(VantaError::new(
                        format!("cannot redefine builtin function `{name}`"),
                        1,
                        1,
                    ));
                }
                let function = Rc::new(FunctionObject {
                    name: name.clone(),
                    params: params.clone(),
                    return_type: return_type.clone(),
                    body: body.clone(),
                });
                self.functions.insert(name.clone(), function);
                if *exported {
                    self.explicit_exports.insert(name.clone());
                }
                Ok(Flow::None)
            }
            Stmt::BuiltinDecl { .. } => Ok(Flow::None),
            Stmt::ExportStar(kind) => {
                if self.export_filter != ExportFilter::None {
                    return Err(VantaError::new(
                        "only one `export *` form is allowed per file",
                        1,
                        1,
                    ));
                }
                self.export_filter = match kind {
                    ExportStarKind::All => ExportFilter::All,
                    ExportStarKind::Funcs => ExportFilter::Funcs,
                    ExportStarKind::Vars => ExportFilter::Vars,
                };
                Ok(Flow::None)
            }
            Stmt::ExportName(name) => {
                let exists = self.functions.contains_key(name) || self.globals.contains_key(name);
                if !exists {
                    return Err(VantaError::new(
                        format!("cannot export undefined name `{name}`"),
                        1,
                        1,
                    ));
                }
                self.explicit_exports.insert(name.clone());
                Ok(Flow::None)
            }
            Stmt::Import { kind, path, alias } => {
                self.exec_import(kind, path, alias)?;
                Ok(Flow::None)
            }
            Stmt::Read { path, name } => {
                let value = self.read_file_text(path)?;
                self.declare(name.clone(), value, true)?;
                Ok(Flow::None)
            }
        }
    }

    fn read_file_text(&self, path: &str) -> Result<Value> {
        let resolved = resolve_read_path(&self.file_path, path)?;
        let contents = fs::read_to_string(&resolved).map_err(|e| {
            VantaError::new(format!("could not read `{path}`: {e}"), 1, 1)
        })?;
        Ok(Value::String(contents))
    }

    fn exec_block(&mut self, body: &[Stmt]) -> ExecResult {
        for stmt in body {
            match self.exec_stmt(stmt)? {
                Flow::None => {}
                other => return Ok(other),
            }
        }
        Ok(Flow::None)
    }

    fn exec_for(
        &mut self,
        index_name: Option<&str>,
        item_name: &str,
        iterable: &Expr,
        body: &[Stmt],
    ) -> ExecResult {
        let collection = self.eval_expr(iterable)?;
        let items = self.collect_iterable(collection)?;

        self.loop_depth += 1;
        let result = (|| {
            for (index, item) in items.into_iter().enumerate() {
                if let Some(name) = index_name {
                    self.declare(name.to_string(), Value::Number(index as i64), true)?;
                }
                self.declare(item_name.to_string(), item, true)?;
                match self.exec_block(body)? {
                    Flow::None | Flow::Continue => {}
                    Flow::Break => break,
                    Flow::Return(value) => return Ok(Flow::Return(value)),
                }
            }
            Ok(Flow::None)
        })();
        self.loop_depth -= 1;
        result
    }

    fn exec_while(
        &mut self,
        condition: &Expr,
        index_name: Option<&str>,
        body: &[Stmt],
    ) -> ExecResult {
        let mut index = 0_i64;
        self.loop_depth += 1;
        let result = (|| {
            loop {
                let cond = self.eval_expr(condition)?;
                if !cond.as_bool()? {
                    break;
                }
                if let Some(name) = index_name {
                    self.declare(name.to_string(), Value::Number(index), true)?;
                }
                match self.exec_block(body)? {
                    Flow::None | Flow::Continue => {}
                    Flow::Break => break,
                    Flow::Return(value) => return Ok(Flow::Return(value)),
                }
                index += 1;
            }
            Ok(Flow::None)
        })();
        self.loop_depth -= 1;
        result
    }

    fn exec_if(
        &mut self,
        condition: &Expr,
        then_body: &[Stmt],
        elifs: &[(Expr, Vec<Stmt>)],
        else_body: Option<&Vec<Stmt>>,
    ) -> ExecResult {
        if self.eval_expr(condition)?.as_bool()? {
            return self.exec_block(then_body);
        }

        for (elif_cond, elif_body) in elifs {
            if self.eval_expr(elif_cond)?.as_bool()? {
                return self.exec_block(elif_body);
            }
        }

        if let Some(body) = else_body {
            return self.exec_block(body);
        }
        Ok(Flow::None)
    }

    fn exec_try(&mut self, body: &[Stmt], catch: Option<&TryCatch>) -> ExecResult {
        match self.exec_block(body) {
            Ok(flow) => Ok(flow),
            Err(err) => {
                let Some(catch) = catch else {
                    return Ok(Flow::None);
                };

                if let Some(name) = &catch.name {
                    let mut fields = HashMap::new();
                    fields.insert("message".to_string(), Value::String(err.message.clone()));
                    fields.insert("code".to_string(), Value::String(err.code.clone()));
                    let error_value = Value::Object {
                        fields,
                        interface_name: None,
                    };

                    let saved = self.save_bindings(std::iter::once(name));
                    self.declare(name.clone(), error_value, true)?;
                    let flow = self.exec_block(&catch.body);
                    self.restore_bindings(saved);
                    flow
                } else {
                    self.exec_block(&catch.body)
                }
            }
        }
    }

    fn exec_match(
        &mut self,
        first: bool,
        scrutinees: &[Expr],
        arms: &[MatchArm],
        default_body: Option<&Vec<Stmt>>,
    ) -> ExecResult {
        let mut values = Vec::with_capacity(scrutinees.len());
        for expr in scrutinees {
            values.push(self.eval_expr(expr)?);
        }

        let mut matched_any = false;
        for arm in arms {
            let mut captures = HashMap::new();
            if !self.pattern_matches(&arm.pattern, &values, &mut captures)? {
                continue;
            }
            matched_any = true;

            let saved = self.save_bindings(captures.keys());
            for (name, value) in captures {
                self.declare(name, value, true)?;
            }

            let flow = self.exec_block(&arm.body)?;
            self.restore_bindings(saved);

            match flow {
                Flow::None => {}
                other => return Ok(other),
            }
            if first {
                break;
            }
        }

        if !matched_any {
            if let Some(body) = default_body {
                return self.exec_block(body);
            }
        }
        Ok(Flow::None)
    }

    fn save_bindings<'a>(
        &self,
        names: impl Iterator<Item = &'a String>,
    ) -> Vec<(String, Option<Binding>)> {
        let mut saved = Vec::new();
        for name in names {
            let previous = if self.function_depth > 0 {
                self.locals.get(name).cloned()
            } else {
                self.globals.get(name).cloned()
            };
            saved.push((name.clone(), previous));
        }
        saved
    }

    fn restore_bindings(&mut self, saved: Vec<(String, Option<Binding>)>) {
        for (name, previous) in saved {
            let map = if self.function_depth > 0 {
                &mut self.locals
            } else {
                &mut self.globals
            };
            match previous {
                Some(binding) => {
                    map.insert(name, binding);
                }
                None => {
                    map.remove(&name);
                }
            }
        }
    }

    fn pattern_matches(
        &mut self,
        pattern: &CasePattern,
        values: &[Value],
        captures: &mut HashMap<String, Value>,
    ) -> Result<bool> {
        match pattern {
            CasePattern::Value(expr) => {
                if values.len() != 1 {
                    return Ok(false);
                }
                let expected = self.eval_expr(expr)?;
                Ok(values_equal(&values[0], &expected))
            }
            CasePattern::Wildcard => Ok(values.len() == 1),
            CasePattern::Capture(name) => {
                if values.len() != 1 {
                    return Ok(false);
                }
                captures.insert(name.clone(), values[0].clone());
                Ok(true)
            }
            CasePattern::Tuple { elements, soft } => {
                if elements.len() != values.len() {
                    return Ok(false);
                }
                if *soft {
                    let mut any_concrete_hit = false;
                    for (element, value) in elements.iter().zip(values.iter()) {
                        match element {
                            CasePattern::Value(expr) => {
                                let expected = self.eval_expr(expr)?;
                                if values_equal(value, &expected) {
                                    any_concrete_hit = true;
                                }
                            }
                            CasePattern::Capture(name) => {
                                captures.insert(name.clone(), value.clone());
                            }
                            CasePattern::Wildcard => {}
                            other => {
                                // Nested aggregates/tuples inside soft slots: treat as concrete if they match.
                                let mut nested = HashMap::new();
                                if self.pattern_matches(
                                    other,
                                    std::slice::from_ref(value),
                                    &mut nested,
                                )? {
                                    any_concrete_hit = true;
                                    captures.extend(nested);
                                }
                            }
                        }
                    }
                    Ok(any_concrete_hit)
                } else {
                    for (element, value) in elements.iter().zip(values.iter()) {
                        let mut nested = HashMap::new();
                        if !self.pattern_matches(element, std::slice::from_ref(value), &mut nested)?
                        {
                            return Ok(false);
                        }
                        for (name, captured) in nested {
                            captures.insert(name, captured);
                        }
                    }
                    Ok(true)
                }
            }
            CasePattern::Sum(expr) => self.match_numeric_aggregate(values, expr, true),
            CasePattern::Multiply(expr) => self.match_numeric_aggregate(values, expr, false),
        }
    }

    fn match_numeric_aggregate(
        &mut self,
        values: &[Value],
        target_expr: &Expr,
        sum: bool,
    ) -> Result<bool> {
        if values.is_empty() {
            return Ok(false);
        }
        let mut acc = if sum { 0.0 } else { 1.0 };
        let mut used_float = false;
        for value in values {
            match value {
                Value::Number(n) => {
                    if sum {
                        acc += *n as f64;
                    } else {
                        acc *= *n as f64;
                    }
                }
                Value::Float(n) => {
                    used_float = true;
                    if sum {
                        acc += *n;
                    } else {
                        acc *= *n;
                    }
                }
                _ => return Ok(false),
            }
        }

        let target = self.eval_expr(target_expr)?;
        let result = if used_float || matches!(&target, Value::Float(_)) {
            Value::Float(acc)
        } else if acc.fract() == 0.0 && acc >= i64::MIN as f64 && acc <= i64::MAX as f64 {
            Value::Number(acc as i64)
        } else {
            Value::Float(acc)
        };
        Ok(values_equal(&result, &target))
    }

    fn collect_iterable(&self, value: Value) -> Result<Vec<Value>> {
        match value {
            Value::Array(items) | Value::Tuple(items) => Ok(items),
            other => Err(VantaError::new(
                format!("cannot iterate over `{}`", other.type_name()),
                1,
                1,
            )),
        }
    }

    fn coerce_to_type(&self, name: &str, expected: &TypeExpr, value: Value) -> Result<Value> {
        match expected {
            TypeExpr::Named(type_name) if type_name == "any" => Ok(value),
            TypeExpr::Named(type_name) if self.interfaces.contains_key(type_name) => {
                self.tag_object_as_interface(name, type_name, value)
            }
            TypeExpr::Array(inner) => match value {
                Value::Array(items) => {
                    let mut coerced = Vec::with_capacity(items.len());
                    for (i, item) in items.into_iter().enumerate() {
                        coerced.push(self.coerce_to_type(
                            &format!("{name}[{i}]"),
                            inner,
                            item,
                        )?);
                    }
                    Ok(Value::Array(coerced))
                }
                other => Err(VantaError::new(
                    format!(
                        "type mismatch for `{name}`: expected `{}`, got `{}`",
                        format_type(expected),
                        other.type_name()
                    ),
                    1,
                    1,
                )),
            },
            TypeExpr::Tuple(parts) => match value {
                Value::Tuple(items) if items.len() == parts.len() => {
                    let mut coerced = Vec::with_capacity(items.len());
                    for (i, (part, item)) in parts.iter().zip(items.into_iter()).enumerate() {
                        coerced.push(self.coerce_to_type(
                            &format!("{name}[{i}]"),
                            part,
                            item,
                        )?);
                    }
                    Ok(Value::Tuple(coerced))
                }
                other => Err(VantaError::new(
                    format!(
                        "type mismatch for `{name}`: expected `{}`, got `{}`",
                        format_type(expected),
                        other.type_name()
                    ),
                    1,
                    1,
                )),
            },
            TypeExpr::Named(type_name)
                if !matches!(
                    type_name.as_str(),
                    "string" | "int" | "float" | "number" | "bool" | "null" | "any" | "function"
                ) && !self.interfaces.contains_key(type_name) =>
            {
                Err(VantaError::new(
                    format!("unknown type `{type_name}`"),
                    1,
                    1,
                ))
            }
            _ => {
                if self.type_matches(expected, &value) {
                    Ok(value)
                } else {
                    Err(VantaError::new(
                        format!(
                            "type mismatch for `{name}`: expected `{}`, got `{}`",
                            format_type(expected),
                            value.type_name()
                        ),
                        1,
                        1,
                    ))
                }
            }
        }
    }

    fn tag_object_as_interface(
        &self,
        context: &str,
        iface_name: &str,
        value: Value,
    ) -> Result<Value> {
        let iface = self.interfaces.get(iface_name).ok_or_else(|| {
            VantaError::new(format!("unknown interface `{iface_name}`"), 1, 1)
        })?;

        let Value::Object { mut fields, .. } = value else {
            return Err(VantaError::new(
                format!(
                    "type mismatch for `{context}`: expected `{iface_name}`, got `{}`",
                    value.type_name()
                ),
                1,
                1,
            ));
        };

        if !iface.free {
            for key in fields.keys() {
                if !iface.fields.iter().any(|(name, _)| name == key) {
                    return Err(VantaError::new(
                        format!(
                            "unexpected field `{key}` for sealed interface `{iface_name}`"
                        ),
                        1,
                        1,
                    ));
                }
            }
        }

        let mut tagged = HashMap::new();
        for (field_name, field_ty) in &iface.fields {
            let Some(field_val) = fields.remove(field_name) else {
                return Err(VantaError::new(
                    format!("missing field `{field_name}` for interface `{iface_name}`"),
                    1,
                    1,
                ));
            };
            let coerced = self.coerce_to_type(
                &format!("{context}.{field_name}"),
                field_ty,
                field_val,
            )?;
            tagged.insert(field_name.clone(), coerced);
        }
        for (key, val) in fields {
            tagged.insert(key, val);
        }

        Ok(Value::Object {
            fields: tagged,
            interface_name: Some(iface_name.to_string()),
        })
    }

    fn type_matches(&self, expected: &TypeExpr, value: &Value) -> bool {
        match (expected, value) {
            (TypeExpr::Named(name), _) if name == "any" => true,
            (TypeExpr::Named(name), Value::String(_)) if name == "string" => true,
            (TypeExpr::Named(name), Value::Number(_)) if name == "int" || name == "number" => true,
            (TypeExpr::Named(name), Value::Float(_)) if name == "float" || name == "number" => true,
            (TypeExpr::Named(name), Value::Bool(_)) if name == "bool" => true,
            (TypeExpr::Named(name), Value::Null) if name == "null" => true,
            (TypeExpr::Named(name), Value::Function(_)) if name == "function" => true,
            (TypeExpr::Named(name), value) if self.interfaces.contains_key(name) => {
                self.object_matches_interface(name, value).is_ok()
            }
            (TypeExpr::Named(_), _) => false,
            (TypeExpr::Array(inner), Value::Array(items)) => {
                items.iter().all(|item| self.type_matches(inner, item))
            }
            (TypeExpr::Tuple(parts), Value::Tuple(items)) => {
                parts.len() == items.len()
                    && parts
                        .iter()
                        .zip(items.iter())
                        .all(|(part, item)| self.type_matches(part, item))
            }
            _ => false,
        }
    }

    fn object_matches_interface(&self, iface_name: &str, value: &Value) -> Result<()> {
        let _ = self.tag_object_as_interface("_", iface_name, value.clone())?;
        Ok(())
    }

    fn declare(&mut self, name: String, value: Value, mutable: bool) -> Result<()> {
        if let Some(existing) = self.binding_in_current_scope(&name) {
            if !existing.mutable {
                return Err(VantaError::new(
                    format!("cannot redeclare const `{name}`"),
                    1,
                    1,
                ));
            }
        }

        let binding = Binding { value, mutable };
        if self.function_depth > 0 {
            self.locals.insert(name, binding);
        } else {
            self.globals.insert(name, binding);
        }
        Ok(())
    }

    fn assign(&mut self, name: &str, value: Value) -> Result<()> {
        if self.function_depth > 0 {
            if let Some(binding) = self.locals.get_mut(name) {
                if !binding.mutable {
                    return Err(VantaError::new(
                        format!("cannot assign to const `{name}`"),
                        1,
                        1,
                    ));
                }
                binding.value = value;
                return Ok(());
            }
        }

        if let Some(binding) = self.globals.get_mut(name) {
            if !binding.mutable {
                return Err(VantaError::new(
                    format!("cannot assign to const `{name}`"),
                    1,
                    1,
                ));
            }
            binding.value = value;
            return Ok(());
        }

        Err(VantaError::new(
            format!("undefined variable `{name}`"),
            1,
            1,
        ))
    }

    fn eval_assign_target(&mut self, target: &AssignTarget) -> Result<Value> {
        match target {
            AssignTarget::Name(name) => self
                .lookup(name)
                .cloned()
                .ok_or_else(|| VantaError::new(format!("undefined variable `{name}`"), 1, 1)),
            AssignTarget::Member { object, field } => self.eval_member(object, field),
        }
    }

    fn assign_to_target(&mut self, target: &AssignTarget, value: Value) -> Result<()> {
        match target {
            AssignTarget::Name(name) => self.assign(name, value),
            AssignTarget::Member { object, field } => {
                let (root, path) = member_assign_path(object, field)?;
                self.assign_member_path(&root, &path, value)
            }
        }
    }

    fn assign_member_path(
        &mut self,
        root: &str,
        path: &[String],
        value: Value,
    ) -> Result<()> {
        if path.is_empty() {
            return Err(VantaError::new("invalid member assignment path", 1, 1));
        }

        {
            let binding = self.binding_mut(root).ok_or_else(|| {
                VantaError::new(format!("undefined variable `{root}`"), 1, 1)
            })?;
            if !binding.mutable {
                return Err(VantaError::new(
                    format!("cannot assign to const `{root}`"),
                    1,
                    1,
                ));
            }
        }

        let field = path.last().unwrap();
        let parent_path = &path[..path.len() - 1];

        let (interface_name, declared_ty) = {
            let mut current = self.lookup(root).ok_or_else(|| {
                VantaError::new(format!("undefined variable `{root}`"), 1, 1)
            })?;
            for segment in parent_path {
                match current {
                    Value::Object { fields, .. } => {
                        current = fields.get(segment).ok_or_else(|| {
                            VantaError::new(
                                format!("object has no field `{segment}`"),
                                1,
                                1,
                            )
                        })?;
                    }
                    other => {
                        return Err(VantaError::new(
                            format!("cannot set field on `{}`", other.type_name()),
                            1,
                            1,
                        ));
                    }
                }
            }
            match current {
                Value::Object { interface_name, .. } => {
                    let iface_name = interface_name.clone();
                    let declared_ty = iface_name.as_ref().and_then(|name| {
                        self.interfaces.get(name).and_then(|iface| {
                            iface
                                .fields
                                .iter()
                                .find(|(n, _)| n == field)
                                .map(|(_, ty)| ty.clone())
                        })
                    });
                    (iface_name, declared_ty)
                }
                other => {
                    return Err(VantaError::new(
                        format!("cannot set field on `{}`", other.type_name()),
                        1,
                        1,
                    ));
                }
            }
        };

        self.ensure_field_writable(interface_name.as_deref(), field)?;
        let value = if let Some(ty) = declared_ty {
            self.coerce_to_type(field, &ty, value)?
        } else {
            value
        };

        let binding = self.binding_mut(root).ok_or_else(|| {
            VantaError::new(format!("undefined variable `{root}`"), 1, 1)
        })?;
        let mut current = &mut binding.value;
        for segment in parent_path {
            match current {
                Value::Object { fields, .. } => {
                    current = fields.get_mut(segment).ok_or_else(|| {
                        VantaError::new(format!("object has no field `{segment}`"), 1, 1)
                    })?;
                }
                other => {
                    return Err(VantaError::new(
                        format!("cannot set field on `{}`", other.type_name()),
                        1,
                        1,
                    ));
                }
            }
        }
        match current {
            Value::Object { fields, .. } => {
                fields.insert(field.clone(), value);
                Ok(())
            }
            other => Err(VantaError::new(
                format!("cannot set field on `{}`", other.type_name()),
                1,
                1,
            )),
        }
    }

    fn ensure_field_writable(
        &self,
        interface_name: Option<&str>,
        field: &str,
    ) -> Result<()> {
        let Some(iface_name) = interface_name else {
            return Ok(());
        };
        let Some(iface) = self.interfaces.get(iface_name) else {
            return Ok(());
        };
        if iface.free || iface.fields.iter().any(|(n, _)| n == field) {
            return Ok(());
        }
        Err(VantaError::new(
            format!(
                "cannot set unknown field `{field}` on sealed interface `{iface_name}`"
            ),
            1,
            1,
        ))
    }

    fn binding_mut(&mut self, name: &str) -> Option<&mut Binding> {
        if self.function_depth > 0 {
            if self.locals.contains_key(name) {
                return self.locals.get_mut(name);
            }
        }
        self.globals.get_mut(name)
    }

    fn binding_in_current_scope(&self, name: &str) -> Option<&Binding> {
        if self.function_depth > 0 {
            self.locals.get(name)
        } else {
            self.globals.get(name)
        }
    }

    fn lookup(&self, name: &str) -> Option<&Value> {
        self.locals
            .get(name)
            .or_else(|| self.globals.get(name))
            .map(|b| &b.value)
    }

    fn eval_expr(&mut self, expr: &Expr) -> Result<Value> {
        match expr {
            Expr::String(s) => Ok(Value::String(s.clone())),
            Expr::Number(n) => Ok(Value::Number(*n)),
            Expr::Float(n) => Ok(Value::Float(*n)),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Null => Ok(Value::Null),
            Expr::UnaryNeg(inner) => match self.eval_expr(inner)? {
                Value::Number(n) => Ok(Value::Number(-n)),
                Value::Float(n) => Ok(Value::Float(-n)),
                other => Err(VantaError::new(
                    format!(
                        "unary `-` requires `int` or `float`, got `{}`",
                        other.type_name()
                    ),
                    1,
                    1,
                )),
            },
            Expr::UnaryNot(inner) => {
                let value = self.eval_expr(inner)?;
                Ok(Value::Bool(!value.as_bool()?))
            }
            Expr::Identifier(name) => {
                if let Some(value) = self.lookup(name) {
                    return Ok(value.clone());
                }
                if let Some(function) = self.functions.get(name) {
                    return Ok(Value::Function(Rc::clone(function)));
                }
                Err(VantaError::new(
                    format!("undefined variable `{name}`"),
                    1,
                    1,
                ))
            }
            Expr::Array(elements) => {
                let mut values = Vec::with_capacity(elements.len());
                for element in elements {
                    values.push(self.eval_expr(element)?);
                }
                Ok(Value::Array(values))
            }
            Expr::Tuple(elements) => {
                let mut values = Vec::with_capacity(elements.len());
                for element in elements {
                    values.push(self.eval_expr(element)?);
                }
                Ok(Value::Tuple(values))
            }
            Expr::Object { fields } => {
                let mut map = HashMap::new();
                for (key, value_expr) in fields {
                    if map.contains_key(key) {
                        return Err(VantaError::new(
                            format!("duplicate object field `{key}`"),
                            1,
                            1,
                        ));
                    }
                    map.insert(key.clone(), self.eval_expr(value_expr)?);
                }
                Ok(Value::Object {
                    fields: map,
                    interface_name: None,
                })
            }
            Expr::Index { object, index } => {
                let object_val = self.eval_expr(object)?;
                let index_val = self.eval_expr(index)?;
                index_value(&object_val, &index_val)
            }
            Expr::Member { object, field } => self.eval_member(object, field),
            Expr::Binary { left, op, right } => match op {
                BinaryOp::And => {
                    let left_val = self.eval_expr(left)?;
                    if !left_val.as_bool()? {
                        return Ok(Value::Bool(false));
                    }
                    let right_val = self.eval_expr(right)?;
                    Ok(Value::Bool(right_val.as_bool()?))
                }
                BinaryOp::Or => {
                    let left_val = self.eval_expr(left)?;
                    if left_val.as_bool()? {
                        return Ok(Value::Bool(true));
                    }
                    let right_val = self.eval_expr(right)?;
                    Ok(Value::Bool(right_val.as_bool()?))
                }
                _ => {
                    let left_val = self.eval_expr(left)?;
                    let right_val = self.eval_expr(right)?;
                    eval_binary(*op, &left_val, &right_val)
                }
            },
            Expr::Ternary {
                condition,
                then_expr,
                else_expr,
            } => {
                if self.eval_expr(condition)?.as_bool()? {
                    self.eval_expr(then_expr)
                } else {
                    self.eval_expr(else_expr)
                }
            }
            Expr::Call { callee, args } => self.eval_call(callee, args),
            Expr::Lambda { params, body } => Ok(Value::Function(Rc::new(FunctionObject {
                name: "<lambda>".to_string(),
                params: params.clone(),
                return_type: None,
                body: body.clone(),
            }))),
        }
    }

    fn eval_member(&mut self, object: &Expr, field: &str) -> Result<Value> {
        let object_val = self.eval_expr(object)?;
        match object_val {
            Value::Module(key) => {
                let cache = self.modules.borrow();
                let module = cache.modules.get(&key).ok_or_else(|| {
                    VantaError::new(format!("module `{key}` is not loaded"), 1, 1)
                })?;
                let exports = exported_names(module);
                if !exports.contains(field) {
                    return Err(VantaError::new(
                        format!("`{field}` is not exported by module"),
                        1,
                        1,
                    ));
                }
                if let Some(function) = module.functions.get(field) {
                    return Ok(Value::Function(Rc::clone(function)));
                }
                if matches!(module.native, Some(NativeModule::Random))
                    && crate::stdlib_random::RANDOM_EXPORTS.contains(&field)
                    || matches!(module.native, Some(NativeModule::Math))
                        && crate::stdlib_math::is_math_function(field)
                    || matches!(module.native, Some(NativeModule::Time))
                        && crate::stdlib_time::is_time_function(field)
                    || matches!(module.native, Some(NativeModule::Json))
                        && crate::stdlib_json::is_json_function(field)
                    || matches!(module.native, Some(NativeModule::Fetch))
                        && crate::stdlib_fetch::is_fetch_function(field)
                    || matches!(module.native, Some(NativeModule::Test))
                        && crate::stdlib_test::is_test_function(field)
                    || matches!(module.native, Some(NativeModule::Gui))
                        && crate::stdlib_gui::is_gui_function(field)
                    || matches!(module.native, Some(NativeModule::Chess))
                        && crate::stdlib_chess::is_chess_function(field)
                    || matches!(module.native, Some(NativeModule::Graph))
                        && crate::stdlib_graph::is_graph_function(field)
                    || matches!(module.native, Some(NativeModule::Rest))
                        && crate::stdlib_rest::is_rest_function(field)
                    || matches!(module.native, Some(NativeModule::Sqlite))
                        && crate::stdlib_sqlite::is_sqlite_function(field)
                    || matches!(module.native, Some(NativeModule::Fs))
                        && crate::stdlib_fs::is_fs_function(field)
                    || matches!(module.native, Some(NativeModule::Stats))
                        && crate::stdlib_stats::is_stats_function(field)
                {
                    return Err(VantaError::new(
                        format!("`{field}` is a function; call it with `()`"),
                        1,
                        1,
                    ));
                }
                module
                    .globals
                    .get(field)
                    .map(|b| b.value.clone())
                    .ok_or_else(|| {
                        VantaError::new(format!("exported name `{field}` not found"), 1, 1)
                    })
            }
            Value::Object { fields, .. } => fields.get(field).cloned().ok_or_else(|| {
                VantaError::new(format!("object has no field `{field}`"), 1, 1)
            }),
            other => Err(VantaError::new(
                format!("cannot access member on `{}`", other.type_name()),
                1,
                1,
            )),
        }
    }

    fn eval_call(&mut self, callee: &Expr, args: &[Expr]) -> Result<Value> {
        match callee {
            Expr::Identifier(name) => self.eval_named_call(name, args),
            Expr::Member { object, field } => {
                let object_val = self.eval_expr(object)?;
                match object_val {
                    Value::Module(key) => self.eval_module_call(&key, field, args),
                    Value::String(s) => {
                        let mut values = Vec::with_capacity(args.len());
                        for arg in args {
                            values.push(self.eval_expr(arg)?);
                        }
                        crate::stdlib_string::call_string_method(&s, field, &values)
                    }
                    Value::Array(items) => {
                        let mut values = Vec::with_capacity(args.len());
                        for arg in args {
                            values.push(self.eval_expr(arg)?);
                        }
                        crate::stdlib_array::call_array_method(&items, field, &values)
                    }
                    Value::Object { fields, .. } => {
                        let Some(Value::Function(function)) = fields.get(field) else {
                            return Err(VantaError::new(
                                format!("cannot call member on `object`"),
                                1,
                                1,
                            ));
                        };
                        let function = Rc::clone(function);
                        let mut values = Vec::with_capacity(args.len());
                        for arg in args {
                            values.push(self.eval_expr(arg)?);
                        }
                        self.invoke_function_with_values(&function.name, &function, values)
                    }
                    other => Err(VantaError::new(
                        format!("cannot call member on `{}`", other.type_name()),
                        1,
                        1,
                    )),
                }
            }
            other => {
                let callee_val = self.eval_expr(other)?;
                match callee_val {
                    Value::Function(function) => {
                        let mut values = Vec::with_capacity(args.len());
                        for arg in args {
                            values.push(self.eval_expr(arg)?);
                        }
                        self.invoke_function_with_values(&function.name, &function, values)
                    }
                    other => Err(VantaError::new(
                        format!("cannot call value of type `{}`", other.type_name()),
                        1,
                        1,
                    )),
                }
            }
        }
    }

    fn eval_module_call(&mut self, module_key: &str, field: &str, args: &[Expr]) -> Result<Value> {
        let native = {
            let cache = self.modules.borrow();
            let module = cache.modules.get(module_key).ok_or_else(|| {
                VantaError::new(format!("module `{module_key}` is not loaded"), 1, 1)
            })?;
            let exports = exported_names(module);
            if !exports.contains(field) {
                return Err(VantaError::new(
                    format!("`{field}` is not exported by module"),
                    1,
                    1,
                ));
            }
            module.native
        };

        if let Some(NativeModule::Random) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_random::call_random(
                &mut self.rng.borrow_mut(),
                field,
                &values,
            );
        }

        if let Some(NativeModule::Math) = native {
            if !crate::stdlib_math::is_math_function(field) {
                return Err(VantaError::new(
                    format!("cannot call `{field}`; it is a value, not a function"),
                    1,
                    1,
                ));
            }
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_math::call_math(field, &values);
        }

        if let Some(NativeModule::Time) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_time::call_time(field, &values);
        }

        if let Some(NativeModule::Json) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_json::call_json(field, &values);
        }

        if let Some(NativeModule::Fetch) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_fetch::call_fetch(field, &values);
        }

        if let Some(NativeModule::Test) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_test::call_test(field, &values);
        }

        if let Some(NativeModule::Gui) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_gui::call_gui(field, &values);
        }

        if let Some(NativeModule::Chess) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_chess::call_chess(field, &values);
        }

        if let Some(NativeModule::Graph) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_graph::call_graph(field, &values);
        }

        if let Some(NativeModule::Rest) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            if field == "listen" {
                return crate::stdlib_rest::listen(self, &values);
            }
            return crate::stdlib_rest::call_rest(field, &values);
        }

        if let Some(NativeModule::Sqlite) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_sqlite::call_sqlite(field, &values);
        }

        if let Some(NativeModule::Fs) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_fs::call_fs(field, &values, &self.file_path);
        }

        if let Some(NativeModule::Stats) = native {
            if !crate::stdlib_stats::is_stats_function(field) {
                return Err(VantaError::new(
                    format!("cannot call `{field}`; it is a value, not a function"),
                    1,
                    1,
                ));
            }
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_stats::call_stats(
                &mut self.rng.borrow_mut(),
                field,
                &values,
            );
        }

        let function = {
            let cache = self.modules.borrow();
            let module = cache.modules.get(module_key).ok_or_else(|| {
                VantaError::new(format!("module `{module_key}` is not loaded"), 1, 1)
            })?;
            if let Some(function) = module.functions.get(field) {
                Some(Rc::clone(function))
            } else if let Some(Binding {
                value: Value::Function(function),
                ..
            }) = module.globals.get(field)
            {
                Some(Rc::clone(function))
            } else {
                None
            }
        }
        .ok_or_else(|| {
            VantaError::new(format!("`{field}` is not a function export"), 1, 1)
        })?;
        self.invoke_function(field, &function, args)
    }

    fn eval_named_call(&mut self, callee: &str, args: &[Expr]) -> Result<Value> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            values.push(self.eval_expr(arg)?);
        }

        if let Some(result) = self.eval_builtin(callee, &values)? {
            return Ok(result);
        }

        if let Some(value) = self.lookup(callee) {
            return match value.clone() {
                Value::Function(function) => {
                    self.invoke_function_with_values(callee, &function, values)
                }
                other => Err(VantaError::new(
                    format!("cannot call value of type `{}`", other.type_name()),
                    1,
                    1,
                )),
            };
        }

        let function = self
            .functions
            .get(callee)
            .cloned()
            .ok_or_else(|| VantaError::new(format!("undefined function `{callee}`"), 1, 1))?;

        self.invoke_function_with_values(callee, &function, values)
    }

    fn eval_builtin(&mut self, callee: &str, values: &[Value]) -> Result<Option<Value>> {
        match callee {
            "print" => {
                let line = values
                    .iter()
                    .map(Value::display)
                    .collect::<Vec<_>>()
                    .join(" ");
                writeln!(self.out.borrow_mut(), "{line}")
                    .map_err(|e| VantaError::new(format!("failed to write output: {e}"), 1, 1))?;
                Ok(Some(Value::Null))
            }
            "range" => Ok(Some(builtin_range(values)?)),
            "len" => Ok(Some(builtin_len(values)?)),
            "str" => Ok(Some(builtin_str(values)?)),
            "int" => Ok(Some(builtin_int(values)?)),
            "float" => Ok(Some(builtin_float(values)?)),
            "type" => Ok(Some(builtin_type(values)?)),
            "read" => {
                expect_arity("read", values, 1, 1)?;
                let Value::String(path) = &values[0] else {
                    return Err(VantaError::new(
                        "`read` expected a string path",
                        1,
                        1,
                    ));
                };
                Ok(Some(self.read_file_text(path)?))
            }
            "input" => {
                expect_arity("input", values, 0, 1)?;
                if let Some(prompt) = values.first() {
                    let Value::String(text) = prompt else {
                        return Err(VantaError::new(
                            "`input` expected a string prompt",
                            1,
                            1,
                        ));
                    };
                    write!(self.out.borrow_mut(), "{text}").map_err(|e| {
                        VantaError::new(format!("failed to write prompt: {e}"), 1, 1)
                    })?;
                    self.out.borrow_mut().flush().map_err(|e| {
                        VantaError::new(format!("failed to flush prompt: {e}"), 1, 1)
                    })?;
                }
                let mut line = String::new();
                let n = self.input.borrow_mut().read_line(&mut line).map_err(|e| {
                    VantaError::new(format!("failed to read input: {e}"), 1, 1)
                })?;
                if n == 0 {
                    return Err(VantaError::new("EOF while reading input", 1, 1));
                }
                if line.ends_with('\n') {
                    line.pop();
                    if line.ends_with('\r') {
                        line.pop();
                    }
                }
                Ok(Some(Value::String(line)))
            }
            "eval" => {
                expect_arity("eval", values, 1, 1)?;
                let Value::String(source) = &values[0] else {
                    return Err(VantaError::new(
                        "`eval` expected a string",
                        1,
                        1,
                    ));
                };
                let tokens = Lexer::new(source).tokenize()?;
                let program = Parser::new(tokens).parse()?;
                let mut last = Value::Null;
                for stmt in &program.statements {
                    match stmt {
                        Stmt::Expr(expr) => {
                            last = self.eval_expr(expr)?;
                        }
                        other => match self.exec_stmt(other)? {
                            Flow::None => {}
                            Flow::Return(value) => last = value,
                            Flow::Break => {
                                return Err(VantaError::new(
                                    "`break` outside of loop in eval",
                                    1,
                                    1,
                                ));
                            }
                            Flow::Continue => {
                                return Err(VantaError::new(
                                    "`continue` outside of loop in eval",
                                    1,
                                    1,
                                ));
                            }
                        },
                    }
                }
                Ok(Some(last))
            }
            _ => Ok(None),
        }
    }

    pub(crate) fn call_function(
        &mut self,
        function: &FunctionObject,
        args: Vec<Value>,
    ) -> Result<Value> {
        self.invoke_function_with_values(&function.name, function, args)
    }

    fn invoke_function(
        &mut self,
        callee: &str,
        function: &FunctionObject,
        args: &[Expr],
    ) -> Result<Value> {
        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            values.push(self.eval_expr(arg)?);
        }
        self.invoke_function_with_values(callee, function, values)
    }

    fn invoke_function_with_values(
        &mut self,
        callee: &str,
        function: &FunctionObject,
        values: Vec<Value>,
    ) -> Result<Value> {
        let previous_locals = std::mem::take(&mut self.locals);
        self.bind_arguments(callee, &function.params, values)?;

        self.function_depth += 1;
        let result = (|| {
            let returned = match self.exec_block(&function.body)? {
                Flow::None => Value::Null,
                Flow::Return(value) => value,
                Flow::Break => {
                    return Err(VantaError::new("`break` outside of loop", 1, 1));
                }
                Flow::Continue => {
                    return Err(VantaError::new("`continue` outside of loop", 1, 1));
                }
            };
            if let Some(expected) = &function.return_type {
                let got = returned.type_name();
                match self.coerce_to_type("return", expected, returned) {
                    Ok(v) => Ok(v),
                    Err(_) => Err(VantaError::new(
                        format!(
                            "return type mismatch for `{callee}`: expected `{}`, got `{got}`",
                            format_type(expected),
                        ),
                        1,
                        1,
                    )),
                }
            } else {
                Ok(returned)
            }
        })();
        self.function_depth -= 1;

        self.locals = previous_locals;
        result
    }

    fn bind_arguments(
        &mut self,
        callee: &str,
        params: &[Param],
        values: Vec<Value>,
    ) -> Result<()> {
        let required = params
            .iter()
            .filter(|p| !p.optional && !p.variadic)
            .count();
        let optional = params.iter().filter(|p| p.optional).count();
        let variadic = params.iter().find(|p| p.variadic);
        let max_fixed = required + optional;

        if values.len() < required {
            return Err(VantaError::new(
                format!(
                    "function `{callee}` expected at least {required} argument(s), got {}",
                    values.len()
                ),
                1,
                1,
            ));
        }
        if variadic.is_none() && values.len() > max_fixed {
            return Err(VantaError::new(
                format!(
                    "function `{callee}` expected at most {max_fixed} argument(s), got {}",
                    values.len()
                ),
                1,
                1,
            ));
        }

        let mut arg_index = 0;
        for param in params {
            if param.variadic {
                let mut rest = values[arg_index..].to_vec();
                if let Some(expected) = &param.type_annotation {
                    for (i, value) in rest.iter_mut().enumerate() {
                        *value = self.coerce_to_type(
                            &format!("{callee} variadic arg {i}"),
                            expected,
                            value.clone(),
                        )?;
                    }
                }
                self.locals.insert(
                    param.name.clone(),
                    Binding {
                        value: Value::Array(rest),
                        mutable: true,
                    },
                );
                break;
            }

            let value = if arg_index < values.len() {
                let value = values[arg_index].clone();
                arg_index += 1;
                if let Some(expected) = &param.type_annotation {
                    self.coerce_to_type(
                        &format!("{callee}.{}", param.name),
                        expected,
                        value,
                    )?
                } else {
                    value
                }
            } else if param.optional {
                Value::Null
            } else {
                unreachable!("required args already validated");
            };

            self.locals.insert(
                param.name.clone(),
                Binding {
                    value,
                    mutable: true,
                },
            );
        }
        Ok(())
    }

    fn exec_import(&mut self, kind: &ImportKind, path: &str, alias: &str) -> Result<()> {
        let module_key = self.load_module(path)?;

        match kind {
            ImportKind::Star => {
                self.declare(alias.to_string(), Value::Module(module_key), false)?;
            }
            ImportKind::Named(name) => {
                let (func, binding) = {
                    let cache = self.modules.borrow();
                    let module = cache.modules.get(&module_key).ok_or_else(|| {
                        VantaError::new(format!("module `{module_key}` is not loaded"), 1, 1)
                    })?;
                    let exports = exported_names(module);
                    if !exports.contains(name) {
                        return Err(VantaError::new(
                            format!("`{name}` is not exported by `{path}`"),
                            1,
                            1,
                        ));
                    }
                    let func = module.functions.get(name).cloned();
                    let binding = module.globals.get(name).cloned();
                    (func, binding)
                };

                match (func, binding) {
                    (Some(_), Some(_)) => {
                        return Err(VantaError::new(
                            format!(
                                "`{name}` is both a function and variable export; rename one"
                            ),
                            1,
                            1,
                        ));
                    }
                    (Some(function), None) => {
                        if is_builtin_name(alias) {
                            return Err(VantaError::new(
                                format!("cannot import as builtin name `{alias}`"),
                                1,
                                1,
                            ));
                        }
                        self.functions.insert(alias.to_string(), function);
                    }
                    (None, Some(binding)) => {
                        self.declare(alias.to_string(), binding.value, false)?;
                    }
                    (None, None) => {
                        return Err(VantaError::new(
                            format!("exported name `{name}` not found in `{path}`"),
                            1,
                            1,
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn load_module(&mut self, import_path: &str) -> Result<String> {
        match resolve_import_path(&self.file_path, import_path) {
            Ok(resolved) => self.load_file_module(import_path, resolved),
            Err(file_err) => {
                if is_native_stdlib_path(import_path) {
                    self.ensure_native_stdlib(import_path)
                } else {
                    Err(file_err)
                }
            }
        }
    }

    fn ensure_native_stdlib(&mut self, import_path: &str) -> Result<String> {
        let key = native_stdlib_key(import_path).ok_or_else(|| {
            VantaError::new(
                format!("unknown stdlib module `{import_path}`"),
                1,
                1,
            )
        })?;

        {
            let cache = self.modules.borrow();
            if let Some(module) = cache.modules.get(key) {
                if module.status == ModuleStatus::Ready {
                    return Ok(key.to_string());
                }
            }
        }

        let data = match key {
            crate::stdlib_random::RANDOM_MODULE_KEY => ModuleData::native_random(),
            crate::stdlib_math::MATH_MODULE_KEY => ModuleData::native_math(),
            crate::stdlib_time::TIME_MODULE_KEY => ModuleData::native_time(),
            crate::stdlib_json::JSON_MODULE_KEY => ModuleData::native_json(),
            crate::stdlib_fetch::FETCH_MODULE_KEY => ModuleData::native_fetch(),
            crate::stdlib_test::TEST_MODULE_KEY => ModuleData::native_test(),
            crate::stdlib_gui::GUI_MODULE_KEY => ModuleData::native_gui(),
            crate::stdlib_chess::CHESS_MODULE_KEY => ModuleData::native_chess(),
            crate::stdlib_graph::GRAPH_MODULE_KEY => ModuleData::native_graph(),
            crate::stdlib_rest::REST_MODULE_KEY => ModuleData::native_rest(),
            crate::stdlib_sqlite::SQLITE_MODULE_KEY => ModuleData::native_sqlite(),
            crate::stdlib_fs::FS_MODULE_KEY => ModuleData::native_fs(),
            crate::stdlib_stats::STATS_MODULE_KEY => ModuleData::native_stats(),
            _ => {
                return Err(VantaError::new(
                    format!("unknown stdlib module `{import_path}`"),
                    1,
                    1,
                ));
            }
        };

        self.modules.borrow_mut().modules.insert(key.to_string(), data);
        Ok(key.to_string())
    }

    fn load_file_module(&mut self, import_path: &str, resolved: PathBuf) -> Result<String> {
        let module_key = module_key_for(&resolved);

        {
            let cache = self.modules.borrow();
            if let Some(module) = cache.modules.get(&module_key) {
                match module.status {
                    ModuleStatus::Ready => return Ok(module_key),
                    ModuleStatus::Loading => {
                        return Err(VantaError::new(
                            format!("circular import detected while loading `{import_path}`"),
                            1,
                            1,
                        ));
                    }
                }
            }
        }

        {
            let mut cache = self.modules.borrow_mut();
            cache
                .modules
                .insert(module_key.clone(), ModuleData::loading());
        }

        let source = fs::read_to_string(&resolved).map_err(|e| {
            VantaError::new(
                format!("could not read module `{import_path}`: {e}"),
                1,
                1,
            )
        })?;
        let tokens = Lexer::new(&source).tokenize()?;
        let program = Parser::new(tokens).parse()?;

        let mut child = Interpreter {
            out: Rc::clone(&self.out),
            input: Rc::clone(&self.input),
            functions: HashMap::new(),
            globals: HashMap::new(),
            locals: HashMap::new(),
            interfaces: HashMap::new(),
            rng: Rc::clone(&self.rng),
            function_depth: 0,
            loop_depth: 0,
            file_path: resolved.clone(),
            module_key: module_key.clone(),
            modules: Rc::clone(&self.modules),
            export_filter: ExportFilter::None,
            explicit_exports: HashSet::new(),
        };
        child.set_name(&module_name_for(&resolved));
        child.interpret(&program)?;

        Ok(module_key)
    }
}

fn is_native_stdlib_path(import_path: &str) -> bool {
    native_stdlib_key(import_path).is_some()
}

fn native_stdlib_key(import_path: &str) -> Option<&'static str> {
    let name = import_path
        .trim_end_matches(".vnt")
        .trim_start_matches("./");
    match name {
        "random" => Some(crate::stdlib_random::RANDOM_MODULE_KEY),
        "math" => Some(crate::stdlib_math::MATH_MODULE_KEY),
        "time" => Some(crate::stdlib_time::TIME_MODULE_KEY),
        "json" => Some(crate::stdlib_json::JSON_MODULE_KEY),
        "fetch" => Some(crate::stdlib_fetch::FETCH_MODULE_KEY),
        "test" => Some(crate::stdlib_test::TEST_MODULE_KEY),
        "gui" => Some(crate::stdlib_gui::GUI_MODULE_KEY),
        "chess" => Some(crate::stdlib_chess::CHESS_MODULE_KEY),
        "graph" => Some(crate::stdlib_graph::GRAPH_MODULE_KEY),
        "rest" => Some(crate::stdlib_rest::REST_MODULE_KEY),
        "sqlite" => Some(crate::stdlib_sqlite::SQLITE_MODULE_KEY),
        "fs" => Some(crate::stdlib_fs::FS_MODULE_KEY),
        "stats" => Some(crate::stdlib_stats::STATS_MODULE_KEY),
        _ => None,
    }
}

fn module_key_for(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

fn module_name_for(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("<module>")
        .to_string()
}

fn resolve_import_path(from_file: &Path, import_path: &str) -> Result<PathBuf> {
    let mut path = PathBuf::from(import_path);
    if path.extension().is_none() {
        path.set_extension("vnt");
    }

    let full = if path.is_absolute() {
        path
    } else {
        let base = from_file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        base.join(path)
    };

    full.canonicalize().map_err(|e| {
        VantaError::new(
            format!("could not resolve module `{import_path}`: {e}"),
            1,
            1,
        )
    })
}

fn resolve_read_path(from_file: &Path, read_path: &str) -> Result<PathBuf> {
    let path = PathBuf::from(read_path);
    let full = if path.is_absolute() {
        path
    } else {
        let base = from_file
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        base.join(path)
    };

    full.canonicalize().map_err(|e| {
        VantaError::new(format!("could not read `{read_path}`: {e}"), 1, 1)
    })
}

fn exported_names(module: &ModuleData) -> HashSet<String> {
    if matches!(
        module.native,
        Some(
            NativeModule::Random
                | NativeModule::Time
                | NativeModule::Json
                | NativeModule::Fetch
                | NativeModule::Test
                | NativeModule::Gui
                | NativeModule::Chess
                | NativeModule::Graph
                | NativeModule::Rest
                | NativeModule::Sqlite
                | NativeModule::Fs
                | NativeModule::Stats,
        )
    ) {
        return module.explicit_exports.clone();
    }

    let mut names = module.explicit_exports.clone();
    match module.export_filter {
        ExportFilter::None => {}
        ExportFilter::All => {
            names.extend(module.functions.keys().cloned());
            names.extend(module.globals.keys().cloned());
        }
        ExportFilter::Funcs => {
            names.extend(module.functions.keys().cloned());
        }
        ExportFilter::Vars => {
            names.extend(module.globals.keys().cloned());
        }
    }
    for name in BUILTIN_NAMES {
        names.remove(*name);
    }
    names
}

const BUILTIN_NAMES: &[&str] = &[
    "print", "range", "len", "str", "int", "float", "type", "read", "input", "eval", "__name__",
];

fn default_stdin() -> BufReader<io::Stdin> {
    BufReader::new(io::stdin())
}

fn is_builtin_name(name: &str) -> bool {
    BUILTIN_NAMES.contains(&name)
}

fn expect_arity(name: &str, values: &[Value], min: usize, max: usize) -> Result<()> {
    if values.len() < min || values.len() > max {
        if min == max {
            return Err(VantaError::new(
                format!("`{name}` expected {min} argument(s), got {}", values.len()),
                1,
                1,
            ));
        }
        return Err(VantaError::new(
            format!(
                "`{name}` expected {min} to {max} argument(s), got {}",
                values.len()
            ),
            1,
            1,
        ));
    }
    Ok(())
}

fn builtin_range(values: &[Value]) -> Result<Value> {
    expect_arity("range", values, 1, 2)?;
    let (start, end) = if values.len() == 1 {
        match &values[0] {
            Value::Number(n) => {
                if *n < 0 {
                    return Err(VantaError::new("`range` count cannot be negative", 1, 1));
                }
                (0, *n)
            }
            other => {
                return Err(VantaError::new(
                    format!(
                        "`range` arguments must be `int`, got `{}`",
                        other.type_name()
                    ),
                    1,
                    1,
                ));
            }
        }
    } else {
        match (&values[0], &values[1]) {
            (Value::Number(start), Value::Number(end)) => (*start, *end),
            (a, b) => {
                return Err(VantaError::new(
                    format!(
                        "`range` arguments must be `int`, got `{}` and `{}`",
                        a.type_name(),
                        b.type_name()
                    ),
                    1,
                    1,
                ));
            }
        }
    };

    let mut items = Vec::new();
    let mut i = start;
    while i < end {
        items.push(Value::Number(i));
        i += 1;
    }
    Ok(Value::Array(items))
}

fn builtin_len(values: &[Value]) -> Result<Value> {
    expect_arity("len", values, 1, 1)?;
    match &values[0] {
        Value::Array(items) | Value::Tuple(items) => Ok(Value::Number(items.len() as i64)),
        Value::String(s) => Ok(Value::Number(s.chars().count() as i64)),
        other => Err(VantaError::new(
            format!("`len` requires array, tuple, or string, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn builtin_str(values: &[Value]) -> Result<Value> {
    expect_arity("str", values, 1, 1)?;
    Ok(Value::String(values[0].display()))
}

fn builtin_int(values: &[Value]) -> Result<Value> {
    expect_arity("int", values, 1, 1)?;
    match &values[0] {
        Value::Number(n) => Ok(Value::Number(*n)),
        Value::Float(n) => {
            if !n.is_finite() {
                return Err(VantaError::new(
                    format!("cannot convert `{}` to `int`", format_float(*n)),
                    1,
                    1,
                ));
            }
            Ok(Value::Number(*n as i64))
        }
        Value::Bool(true) => Ok(Value::Number(1)),
        Value::Bool(false) => Ok(Value::Number(0)),
        Value::String(s) => s.parse::<i64>().map(Value::Number).map_err(|_| {
            VantaError::new(format!("cannot convert string `{s}` to `int`"), 1, 1)
        }),
        other => Err(VantaError::new(
            format!("cannot convert `{}` to `int`", other.type_name()),
            1,
            1,
        )),
    }
}

fn builtin_float(values: &[Value]) -> Result<Value> {
    expect_arity("float", values, 1, 1)?;
    match &values[0] {
        Value::Float(n) => Ok(Value::Float(*n)),
        Value::Number(n) => Ok(Value::Float(*n as f64)),
        Value::Bool(true) => Ok(Value::Float(1.0)),
        Value::Bool(false) => Ok(Value::Float(0.0)),
        Value::String(s) => s.parse::<f64>().map(Value::Float).map_err(|_| {
            VantaError::new(format!("cannot convert string `{s}` to `float`"), 1, 1)
        }),
        other => Err(VantaError::new(
            format!("cannot convert `{}` to `float`", other.type_name()),
            1,
            1,
        )),
    }
}

fn builtin_type(values: &[Value]) -> Result<Value> {
    expect_arity("type", values, 1, 1)?;
    Ok(Value::String(values[0].type_name()))
}

fn member_assign_path(object: &Expr, field: &str) -> Result<(String, Vec<String>)> {
    let mut path = vec![field.to_string()];
    let mut current = object;
    loop {
        match current {
            Expr::Identifier(name) => {
                path.reverse();
                return Ok((name.clone(), path));
            }
            Expr::Member {
                object: inner,
                field: next,
            } => {
                path.push(next.clone());
                current = inner;
            }
            _ => {
                return Err(VantaError::new(
                    "member assignment target must start with a variable",
                    1,
                    1,
                ));
            }
        }
    }
}

fn index_value(object: &Value, index: &Value) -> Result<Value> {
    let Value::Number(i) = index else {
        return Err(VantaError::new(
            format!("index must be `int`, got `{}`", index.type_name()),
            1,
            1,
        ));
    };
    if *i < 0 {
        return Err(VantaError::new("index out of bounds", 1, 1));
    }
    let idx = *i as usize;

    match object {
        Value::Array(items) | Value::Tuple(items) => items.get(idx).cloned().ok_or_else(|| {
            VantaError::new(
                format!("index {i} out of bounds for length {}", items.len()),
                1,
                1,
            )
        }),
        Value::String(s) => {
            let ch = s.chars().nth(idx).ok_or_else(|| {
                VantaError::new(
                    format!("index {i} out of bounds for string length {}", s.chars().count()),
                    1,
                    1,
                )
            })?;
            Ok(Value::String(ch.to_string()))
        }
        other => Err(VantaError::new(
            format!("cannot index into `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn eval_binary(op: BinaryOp, left: &Value, right: &Value) -> Result<Value> {
    match op {
        BinaryOp::And | BinaryOp::Or => unreachable!("logical ops are short-circuited in eval_expr"),
        BinaryOp::EqualEqual => Ok(Value::Bool(values_equal(left, right))),
        BinaryOp::BangEqual => Ok(Value::Bool(!values_equal(left, right))),
        BinaryOp::Greater
        | BinaryOp::GreaterEqual
        | BinaryOp::Less
        | BinaryOp::LessEqual => {
            let (l, r) = expect_numeric_f64(op, left, right)?;
            let result = match op {
                BinaryOp::Greater => l > r,
                BinaryOp::GreaterEqual => l >= r,
                BinaryOp::Less => l < r,
                BinaryOp::LessEqual => l <= r,
                _ => unreachable!(),
            };
            Ok(Value::Bool(result))
        }
        BinaryOp::Add => match (left, right) {
            (Value::Number(l), Value::Number(r)) => Ok(Value::Number(l + r)),
            (Value::String(l), Value::String(r)) => Ok(Value::String(format!("{l}{r}"))),
            (Value::String(l), r) => Ok(Value::String(format!("{l}{}", r.display()))),
            (l, Value::String(r)) => Ok(Value::String(format!("{}{r}", l.display()))),
            (l, r) if is_numeric(l) && is_numeric(r) => {
                let (lf, rf) = to_f64_pair(l, r);
                Ok(Value::Float(lf + rf))
            }
            _ => Err(VantaError::new(
                format!(
                    "operator `+` requires numeric or string operands, got `{}` and `{}`",
                    left.type_name(),
                    right.type_name()
                ),
                1,
                1,
            )),
        },
        BinaryOp::Sub => eval_numeric_arith(op, left, right, |l, r| l - r, |l, r| l - r),
        BinaryOp::Mul => eval_numeric_arith(op, left, right, |l, r| l * r, |l, r| l * r),
        BinaryOp::Div => match (left, right) {
            (Value::Number(l), Value::Number(r)) => {
                if *r == 0 {
                    return Err(VantaError::new("division by zero", 1, 1));
                }
                Ok(Value::Number(l / r))
            }
            (l, r) if is_numeric(l) && is_numeric(r) => {
                let (lf, rf) = to_f64_pair(l, r);
                if rf == 0.0 {
                    return Err(VantaError::new("division by zero", 1, 1));
                }
                Ok(Value::Float(lf / rf))
            }
            _ => Err(numeric_op_error(op, left, right)),
        },
        BinaryOp::FloorDiv => {
            let (l, r) = expect_ints(op, left, right)?;
            if r == 0 {
                return Err(VantaError::new("division by zero", 1, 1));
            }
            Ok(Value::Number(floor_div(l, r)))
        }
        BinaryOp::Mod => {
            let (l, r) = expect_ints(op, left, right)?;
            if r == 0 {
                return Err(VantaError::new("modulo by zero", 1, 1));
            }
            Ok(Value::Number(l % r))
        }
        BinaryOp::Pow => match (left, right) {
            (Value::Number(l), Value::Number(r)) => {
                if *r < 0 {
                    return Err(VantaError::new(
                        "integer exponentiation with negative exponent is not supported",
                        1,
                        1,
                    ));
                }
                if *r > u32::MAX as i64 {
                    return Err(VantaError::new("exponent too large", 1, 1));
                }
                Ok(Value::Number(l.pow(*r as u32)))
            }
            (l, r) if is_numeric(l) && is_numeric(r) => {
                let (lf, rf) = to_f64_pair(l, r);
                Ok(Value::Float(lf.powf(rf)))
            }
            _ => Err(numeric_op_error(op, left, right)),
        },
    }
}

fn eval_numeric_arith(
    op: BinaryOp,
    left: &Value,
    right: &Value,
    int_op: fn(i64, i64) -> i64,
    float_op: fn(f64, f64) -> f64,
) -> Result<Value> {
    match (left, right) {
        (Value::Number(l), Value::Number(r)) => Ok(Value::Number(int_op(*l, *r))),
        (l, r) if is_numeric(l) && is_numeric(r) => {
            let (lf, rf) = to_f64_pair(l, r);
            Ok(Value::Float(float_op(lf, rf)))
        }
        _ => Err(numeric_op_error(op, left, right)),
    }
}

fn is_numeric(value: &Value) -> bool {
    matches!(value, Value::Number(_) | Value::Float(_))
}

fn to_f64_pair(left: &Value, right: &Value) -> (f64, f64) {
    (as_f64(left).unwrap(), as_f64(right).unwrap())
}

fn as_f64(value: &Value) -> Option<f64> {
    match value {
        Value::Number(n) => Some(*n as f64),
        Value::Float(n) => Some(*n),
        _ => None,
    }
}

fn expect_ints(op: BinaryOp, left: &Value, right: &Value) -> Result<(i64, i64)> {
    match (left, right) {
        (Value::Number(l), Value::Number(r)) => Ok((*l, *r)),
        _ => Err(VantaError::new(
            format!(
                "operator `{}` requires int operands, got `{}` and `{}`",
                op_symbol(op),
                left.type_name(),
                right.type_name()
            ),
            1,
            1,
        )),
    }
}

fn expect_numeric_f64(op: BinaryOp, left: &Value, right: &Value) -> Result<(f64, f64)> {
    match (as_f64(left), as_f64(right)) {
        (Some(l), Some(r)) => Ok((l, r)),
        _ => Err(numeric_op_error(op, left, right)),
    }
}

fn numeric_op_error(op: BinaryOp, left: &Value, right: &Value) -> VantaError {
    VantaError::new(
        format!(
            "operator `{}` requires numeric operands, got `{}` and `{}`",
            op_symbol(op),
            left.type_name(),
            right.type_name()
        ),
        1,
        1,
    )
}

fn floor_div(a: i64, b: i64) -> i64 {
    let q = a / b;
    let r = a % b;
    if r != 0 && (r < 0) != (b < 0) {
        q - 1
    } else {
        q
    }
}

pub(crate) fn values_equal(left: &Value, right: &Value) -> bool {
    match (left, right) {
        (Value::Number(l), Value::Float(r)) => (*l as f64) == *r,
        (Value::Float(l), Value::Number(r)) => *l == (*r as f64),
        _ => left == right,
    }
}

fn format_float(n: f64) -> String {
    if n.is_nan() {
        return "nan".to_string();
    }
    if n.is_infinite() {
        return if n.is_sign_negative() {
            "-inf".to_string()
        } else {
            "inf".to_string()
        };
    }
    let s = format!("{n}");
    if s.contains('.') || s.contains('e') || s.contains('E') {
        s
    } else {
        format!("{s}.0")
    }
}

fn value_to_error(value: &Value) -> VantaError {
    match value {
        Value::String(message) => VantaError::new(message.clone(), 1, 1),
        Value::Object { fields, .. } => {
            let message = match fields.get("message") {
                Some(Value::String(s)) => s.clone(),
                Some(other) => other.display(),
                None => value.display(),
            };
            let code = match fields.get("code") {
                Some(Value::String(s)) => s.clone(),
                Some(other) => other.display(),
                None => "Error".to_string(),
            };
            VantaError::with_code(message, code, 1, 1)
        }
        other => VantaError::new(other.display(), 1, 1),
    }
}

fn op_symbol(op: BinaryOp) -> &'static str {
    match op {
        BinaryOp::EqualEqual => "==",
        BinaryOp::BangEqual => "!=",
        BinaryOp::Greater => ">",
        BinaryOp::GreaterEqual => ">=",
        BinaryOp::Less => "<",
        BinaryOp::LessEqual => "<=",
        BinaryOp::And => "and",
        BinaryOp::Or => "or",
        BinaryOp::Add => "+",
        BinaryOp::Sub => "-",
        BinaryOp::Mul => "*",
        BinaryOp::Div => "/",
        BinaryOp::FloorDiv => "//",
        BinaryOp::Mod => "%",
        BinaryOp::Pow => "**",
    }
}

fn format_type(ty: &TypeExpr) -> String {
    match ty {
        TypeExpr::Named(name) => name.clone(),
        TypeExpr::Array(inner) => format!("{}[]", format_type(inner)),
        TypeExpr::Tuple(parts) => {
            let inner = parts.iter().map(format_type).collect::<Vec<_>>().join(", ");
            format!("({inner})")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn run(source: &str) -> String {
        run_with_input(source, "")
    }

    fn run_with_input(source: &str, stdin: &str) -> String {
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        let mut buf = Vec::new();
        let input = io::Cursor::new(stdin.as_bytes().to_vec());
        Interpreter::with_io(&mut buf, input)
            .interpret(&program)
            .unwrap();
        String::from_utf8(buf).unwrap()
    }

    fn run_err(source: &str) -> String {
        run_err_with_input(source, "")
    }

    fn run_err_with_input(source: &str, stdin: &str) -> String {
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        let mut buf = Vec::new();
        let input = io::Cursor::new(stdin.as_bytes().to_vec());
        Interpreter::with_io(&mut buf, input)
            .interpret(&program)
            .unwrap_err()
            .message
    }

    #[test]
    fn array_and_for_loop() {
        let source = r#"
var list: int[] = [1, 2, 3]
for index, item in list {
  print(index, item)
}
"#;
        assert_eq!(run(source), "0 1\n1 2\n2 3\n");
    }

    #[test]
    fn tuple_and_for_loop() {
        let source = r#"
var t = (10, 20, 30)
for i, item in t {
  print(i, item)
}
"#;
        assert_eq!(run(source), "0 10\n1 20\n2 30\n");
    }

    #[test]
    fn typed_tuple() {
        let source = r#"
var t: (int, int, int) = (1, 2, 3)
print(t)
"#;
        assert_eq!(run(source), "(1, 2, 3)\n");
    }

    #[test]
    fn array_type_mismatch() {
        let source = r#"var list: int[] = ["a", "b"]"#;
        assert!(run_err(source).contains("type mismatch"));
    }

    #[test]
    fn const_cannot_be_reassigned() {
        let source = r#"
const x: string = "Test"
x = "Nope"
"#;
        assert!(run_err(source).contains("cannot assign to const `x`"));
    }

    #[test]
    fn bool_and_while() {
        let source = r#"
var x: bool = True
while x {
  print("once")
  x = False
}
"#;
        assert_eq!(run(source), "once\n");
    }

    #[test]
    fn while_iterate() {
        let source = r#"
var x: bool = True
while x iterate i {
  print(i)
  x = False
}
"#;
        assert_eq!(run(source), "0\n");
    }

    #[test]
    fn if_elif_else() {
        let source = r#"
var a: bool = False
var b: bool = True
if a {
  print("a")
} elif b {
  print("b")
} else {
  print("c")
}
"#;
        assert_eq!(run(source), "b\n");
    }

    #[test]
    fn if_colon_suite() {
        let source = r#"
var a: bool = False
var b: bool = True
if a:
  print("a")
elif b:
  print("b")
else:
  print("c")
"#;
        assert_eq!(run(source), "b\n");
    }

    #[test]
    fn name_is_main_for_entry_script() {
        let source = r#"
print(__name__)
if __name__ == "__main__":
  print("run")
"#;
        assert_eq!(run(source), "__main__\nrun\n");
    }

    #[test]
    fn match_single_and_default() {
        let source = r#"
var value = 2
match value {
  case 1 { print("one") }
  case 2 { print("two") }
  default { print("other") }
}
match 9 {
  case 1 { print("no") }
  default { print("fallback") }
}
"#;
        assert_eq!(run(source), "two\nfallback\n");
    }

    #[test]
    fn match_multi_exact_soft_wildcard_capture() {
        let source = r#"
match 1, 2 {
  case (1, 2) { print("exact") }
  case (1, 2)? { print("soft") }
  case (1, ?) { print("wild") }
  case (?x, 2) { print(x) }
}
"#;
        assert_eq!(run(source), "exact\nsoft\nwild\n1\n");
    }

    #[test]
    fn match_first_stops_after_first_hit() {
        let source = r#"
match first 1, 2 {
  case (1, 2) { print("exact") }
  case (1, 2)? { print("soft") }
  default { print("no") }
}
"#;
        assert_eq!(run(source), "exact\n");
    }

    #[test]
    fn match_sum_and_multiply() {
        let source = r#"
match 2, 3, 5 {
  case sum(10) { print("sum") }
  case multiply(30) { print("prod") }
}
match 2, "x" {
  case sum(2) { print("bad") }
  default { print("skip") }
}
"#;
        assert_eq!(run(source), "sum\nprod\nskip\n");
    }

    #[test]
    fn match_return_stops_further_arms() {
        let source = r#"
func run() {
  match 1, 2 {
    case (1, ?) {
      print("a")
      return
    }
    case (?, 2) { print("b") }
  }
  print("after")
}
run()
"#;
        assert_eq!(run(source), "a\n");
    }

    #[test]
    fn match_arity_mismatch_errors() {
        let source = r#"
match 1, 2 {
  case 1 { print("no") }
}
"#;
        let err = Parser::new(Lexer::new(source).tokenize().unwrap())
            .parse()
            .unwrap_err()
            .message;
        assert!(err.contains("tuple pattern") || err.contains("slot"));
    }

    #[test]
    fn try_catch_binds_error_object() {
        let source = r#"
try {
  print(missing)
} catch(error) {
  print(error.message)
  print(error.code)
}
print("after")
"#;
        let out = run(source);
        assert!(out.contains("undefined variable `missing`"));
        assert!(out.contains("Error\n"));
        assert!(out.ends_with("after\n"));
    }

    #[test]
    fn try_bare_catch_and_optional_catch() {
        let bare = r#"
try {
  print(missing)
} catch {
  print("handled")
}
print("ok")
"#;
        assert_eq!(run(bare), "handled\nok\n");

        let no_catch = r#"
try {
  print(missing)
}
print("continued")
"#;
        assert_eq!(run(no_catch), "continued\n");
    }

    #[test]
    fn try_preserves_break_and_return() {
        let source = r#"
for i in range(3) {
  try {
    if i == 1 { break }
    print(i)
  } catch {
    print("no")
  }
}
func run() {
  try {
    return 7
  } catch {
    print("no")
  }
  print("after")
}
print(run())
"#;
        assert_eq!(run(source), "0\n7\n");
    }

    #[test]
    fn try_nested_catches_catch_body_error() {
        let source = r#"
try {
  try {
    print(missing)
  } catch {
    print(also_missing)
  }
} catch(error) {
  print("outer")
  print(error.code)
}
"#;
        assert_eq!(run(source), "outer\nError\n");
    }

    #[test]
    fn try_catch_binding_does_not_leak() {
        let source = r#"
var error = "outer"
try {
  print(missing)
} catch(error) {
  print(error.code)
}
print(error)
"#;
        assert_eq!(run(source), "Error\nouter\n");
    }

    #[test]
    fn throw_string_is_catchable() {
        let source = r#"
try {
  throw "boom"
} catch(error) {
  print(error.message)
  print(error.code)
}
"#;
        assert_eq!(run(source), "boom\nError\n");
    }

    #[test]
    fn throw_object_preserves_message_and_code() {
        let source = r#"
try {
  throw { message: "nope", code: "Custom" }
} catch(error) {
  print(error.message)
  print(error.code)
}
"#;
        assert_eq!(run(source), "nope\nCustom\n");
    }

    #[test]
    fn throw_uncatched_aborts() {
        assert!(run_err(r#"throw "fail""#).contains("fail"));
    }

    #[test]
    fn comparison_operators() {
        let source = r#"
if 1 == 1 { print("eq") }
if 1 != 2 { print("ne") }
if 3 > 2 { print("gt") }
if 2 < 3 { print("lt") }
if 3 >= 3 { print("ge") }
if 2 <= 3 { print("le") }
"#;
        assert_eq!(run(source), "eq\nne\ngt\nlt\nge\nle\n");
    }

    #[test]
    fn logical_operators() {
        let source = r#"
if True and True { print("and") }
if True && True { print("amp") }
if False or True { print("or") }
if False || True { print("pipe") }
if not False { print("not") }
if !False { print("bang") }
if True and False or True { print("prec") }
if not False and True { print("unot") }
"#;
        assert_eq!(
            run(source),
            "and\namp\nor\npipe\nnot\nbang\nprec\nunot\n"
        );
    }

    #[test]
    fn logical_short_circuit() {
        let source = r#"
func boom() {
  print("boom")
  return True
}
if False and boom() { print("no") }
if True or boom() { print("yes") }
"#;
        assert_eq!(run(source), "yes\n");
    }

    #[test]
    fn logical_requires_bool() {
        assert!(run_err("if 1 and True { print(\"x\") }").contains("expected `bool`"));
        assert!(run_err("if not 1 { print(\"x\") }").contains("expected `bool`"));
    }

    #[test]
    fn ternary_operator() {
        let source = r#"
var age = 16
print((age < 18) ? "Minor" : "Adult")
age = 30
print(age < 18 ? "Minor" : age < 65 ? "Adult" : "Senior")
age = 70
print(age < 18 ? "Minor" : age < 65 ? "Adult" : "Senior")
"#;
        assert_eq!(run(source), "Minor\nAdult\nSenior\n");
    }

    #[test]
    fn ternary_short_circuits() {
        let source = r#"
func boom() {
  print("boom")
  return "x"
}
print(True ? "yes" : boom())
print(False ? boom() : "no")
"#;
        assert_eq!(run(source), "yes\nno\n");
    }

    #[test]
    fn ternary_requires_bool() {
        assert!(run_err("print(1 ? \"a\" : \"b\")").contains("expected `bool`"));
    }

    #[test]
    fn while_with_comparison() {
        let source = r#"
var n: int = 0
while n < 3 {
  print(n)
  if n == 0 { n = 1 } elif n == 1 { n = 2 } else { n = 3 }
}
"#;
        assert_eq!(run(source), "0\n1\n2\n");
    }

    #[test]
    fn break_and_continue() {
        let source = r#"
var list: int[] = [1, 2, 3, 4]
for i, item in list {
  if item == 2 { continue }
  if item == 4 { break }
  print(item)
}
"#;
        assert_eq!(run(source), "1\n3\n");
    }

    #[test]
    fn return_from_function() {
        let source = r#"
func first() {
  return "hi"
  print("nope")
}
print(first())
"#;
        assert_eq!(run(source), "hi\n");
    }

    #[test]
    fn break_outside_loop_errors() {
        assert!(run_err("break").contains("`break` outside of loop"));
    }

    #[test]
    fn typed_and_optional_params() {
        let source = r#"
func greet(name: string, title?: string) {
  if title == null {
    return name
  }
  return title
}
print(greet("Ada"))
print(greet("Ada", "Dr"))
"#;
        assert_eq!(run(source), "Ada\nDr\n");
    }

    #[test]
    fn variadic_params() {
        let source = r#"
func show(args*) {
  print(args[0])
  print(args[1])
  print(args[2])
}
show(10, 20, 30)
"#;
        assert_eq!(run(source), "10\n20\n30\n");
    }

    #[test]
    fn return_type_annotation() {
        let source = r#"
func double(n: int) -> int {
  return n
}
print(double(7))
"#;
        assert_eq!(run(source), "7\n");
    }

    #[test]
    fn return_type_mismatch() {
        let source = r#"
func bad() -> int {
  return "nope"
}
bad()
"#;
        assert!(run_err(source).contains("return type mismatch"));
    }

    #[test]
    fn arithmetic_and_compound_assign() {
        let source = r#"
var x: int = 10
x += 5
print(x)
print(2 + 3 * 4)
print(2 ** 3)
print(7 // 2)
print(7 % 2)
x -= 1
x *= 2
x /= 2
print(x)
"#;
        assert_eq!(run(source), "15\n14\n8\n3\n1\n14\n");
    }

    #[test]
    fn string_plus_coerces_other_operand() {
        let source = r#"
print("Choose an option:"+1)
print(2+"x")
print("a"+True)
print("n="+null)
"#;
        assert_eq!(run(source), "Choose an option:1\n2x\naTrue\nn=null\n");
    }

    fn write_module(dir: &std::path::Path, name: &str, source: &str) -> std::path::PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, source).unwrap();
        path
    }

    fn run_file(path: &std::path::Path) -> String {
        let source = std::fs::read_to_string(path).unwrap();
        let mut buf = Vec::new();
        Interpreter::with_writer_and_path(&mut buf, path.to_path_buf())
            .interpret(&Parser::new(Lexer::new(&source).tokenize().unwrap()).parse().unwrap())
            .unwrap();
        String::from_utf8(buf).unwrap()
    }

    fn run_file_err(path: &std::path::Path) -> String {
        let source = std::fs::read_to_string(path).unwrap();
        let mut buf = Vec::new();
        Interpreter::with_writer_and_path(&mut buf, path.to_path_buf())
            .interpret(&Parser::new(Lexer::new(&source).tokenize().unwrap()).parse().unwrap())
            .unwrap_err()
            .message
    }

    #[test]
    fn name_is_module_stem_when_imported() {
        let dir = std::env::temp_dir().join(format!("vanta_mod_name_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        write_module(
            &dir,
            "lib.vnt",
            r#"
export *
export var who = __name__
if __name__ == "__main__":
  print("should not run")
"#,
        );
        let main = write_module(
            &dir,
            "main.vnt",
            r#"
import * from "lib" as lib
print(__name__)
print(lib.who)
"#,
        );

        assert_eq!(run_file(&main), "__main__\nlib\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn star_and_named_import() {
        let dir = std::env::temp_dir().join(format!("vanta_mod_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        write_module(
            &dir,
            "lib.vnt",
            r#"
export *
func add(a, b) {
  return a + b
}
var x = 42
"#,
        );
        let main = write_module(
            &dir,
            "main.vnt",
            r#"
import * from "lib" as lib
import add from "lib.vnt" as sum
print(lib.x)
print(lib.add(1, 2))
print(sum(3, 4))
"#,
        );

        assert_eq!(run_file(&main), "42\n3\n7\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_star_anywhere_in_file() {
        let dir = std::env::temp_dir().join(format!("vanta_mod_star_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        write_module(
            &dir,
            "lib.vnt",
            r#"
func hidden() {
  return 1
}
var visible = 9
export *:var
"#,
        );
        let main = write_module(
            &dir,
            "main.vnt",
            r#"
import * from "lib" as lib
print(lib.visible)
"#,
        );
        assert_eq!(run_file(&main), "9\n");

        let bad = write_module(
            &dir,
            "bad.vnt",
            r#"
import * from "lib" as lib
print(lib.hidden())
"#,
        );
        assert!(run_file_err(&bad).contains("not exported"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_func_and_export_name() {
        let dir = std::env::temp_dir().join(format!("vanta_mod_exp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        write_module(
            &dir,
            "lib.vnt",
            r#"
export func greet() {
  return "hi"
}
var secret = 1
const ok = 2
export ok
"#,
        );
        let main = write_module(
            &dir,
            "main.vnt",
            r#"
import greet from "lib" as g
import ok from "lib" as value
print(g())
print(value)
"#,
        );
        assert_eq!(run_file(&main), "hi\n2\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn builtins_range_len_str_int_type() {
        let source = r#"
print(range(3))
print(range(2, 5))
print(len([1, 2, 3]))
print(len("hi"))
print(str(42))
print(int("7"))
print(int(True))
print(type(1))
print(type([1]))
"#;
        assert_eq!(
            run(source),
            "[0, 1, 2]\n[2, 3, 4]\n3\n2\n42\n7\n1\nint\nint[]\n"
        );
    }

    #[test]
    fn for_single_binder_with_range() {
        let source = r#"
for i in range(3) {
  print(i)
}
"#;
        assert_eq!(run(source), "0\n1\n2\n");
    }

    #[test]
    fn cannot_redefine_builtin() {
        assert!(run_err("func range() {}").contains("cannot redefine builtin"));
    }

    #[test]
    fn builtin_decl_is_noop() {
        let source = r#"
builtin range(n: int) -> int[]
print(range(2))
"#;
        assert_eq!(run(source), "[0, 1]\n");
    }

    #[test]
    fn missing_export_and_circular_import() {
        let dir = std::env::temp_dir().join(format!("vanta_mod_err_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        write_module(
            &dir,
            "lib.vnt",
            r#"
func private() {
  return 1
}
"#,
        );
        let missing = write_module(
            &dir,
            "missing.vnt",
            r#"
import private from "lib" as p
print(p())
"#,
        );
        assert!(run_file_err(&missing).contains("not exported"));

        write_module(
            &dir,
            "a.vnt",
            r#"
import * from "b" as b
"#,
        );
        write_module(
            &dir,
            "b.vnt",
            r#"
import * from "a" as a
"#,
        );
        let cycle = dir.join("a.vnt");
        assert!(run_file_err(&cycle).contains("circular import"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn free_interface_objects() {
        let source = r#"
interface free Test {
  x: string
  y: int[]
  t: any
}

var obj: Test = {
  x: "test",
  y: [1, 2, 3],
  t: 10
}

obj.h = 10
print(obj.x)
print(obj.h)
print(obj.t)
obj.t = "now string"
print(obj.t)
obj.y[0]
print(type(obj))
"#;
        assert_eq!(run(source), "test\n10\n10\nnow string\nTest\n");
    }

    #[test]
    fn sealed_interface_rejects_extra_fields() {
        let source = r#"
interface Point {
  x: int
  y: int
}

var p: Point = {
  x: 1,
  y: 2,
  z: 3
}
"#;
        assert!(run_err(source).contains("unexpected field `z`"));
    }

    #[test]
    fn sealed_interface_rejects_member_assign() {
        let source = r#"
interface Point {
  x: int
  y: int
}

var p: Point = {
  x: 1,
  y: 2
}
p.z = 3
"#;
        assert!(run_err(source).contains("sealed interface"));
    }

    #[test]
    fn sealed_interface_allows_declared_assign() {
        let source = r#"
interface Point {
  x: int
  y: int
}

var p: Point = { x: 1, y: 2 }
p.x += 4
print(p.x)
"#;
        assert_eq!(run(source), "5\n");
    }

    #[test]
    fn interface_missing_field_and_type_errors() {
        assert!(run_err(
            r#"
interface Point { x: int y: int }
var p: Point = { x: 1 }
"#
        )
        .contains("missing field `y`"));

        assert!(run_err(
            r#"
interface Point { x: int y: int }
var p: Point = { x: "a", y: 2 }
"#
        )
        .contains("type mismatch"));
    }

    #[test]
    fn untyped_object_is_free_form() {
        let source = r#"
var o = { a: 1 }
o.b = 2
print(o.a)
print(o.b)
"#;
        assert_eq!(run(source), "1\n2\n");
    }

    #[test]
    fn random_stdlib_module() {
        let source = r#"
import random from "random"
random.seed(1)
print(random.int(1, 1))
print(random.bool())
print(random.sign())
print(random.chance(100))
print(random.chance(0))
print(random.choice([10, 10, 10]))
print(random.index(1))
var shuffled = random.shuffle([1, 2])
print(len(shuffled))
var sampled = random.sample([1, 2, 3], 2)
print(len(sampled))
var bytes = random.bytes(3)
print(len(bytes))
var filled = random.fill(4, 5, 5)
print(filled[0])
print(random.int(5))
"#;
        let out = run(source);
        let lines: Vec<_> = out.lines().collect();
        assert_eq!(lines[0], "1");
        assert!(lines[1] == "True" || lines[1] == "False");
        assert!(lines[2] == "1" || lines[2] == "-1");
        assert_eq!(lines[3], "True");
        assert_eq!(lines[4], "False");
        assert_eq!(lines[5], "10");
        assert_eq!(lines[6], "0");
        assert_eq!(lines[7], "2");
        assert_eq!(lines[8], "2");
        assert_eq!(lines[9], "3");
        assert_eq!(lines[10], "5");
        let n: i64 = lines[11].parse().unwrap();
        assert!((0..5).contains(&n));
    }

    #[test]
    fn random_seed_is_deterministic() {
        let a = run(
            r#"
import random from "random"
random.seed(99)
print(random.int(0, 1000))
print(random.int(0, 1000))
"#,
        );
        let b = run(
            r#"
import random from "random"
random.seed(99)
print(random.int(0, 1000))
print(random.int(0, 1000))
"#,
        );
        assert_eq!(a, b);
    }

    #[test]
    fn float_literals_ops_and_builtins() {
        let source = r#"
print(type(1.5))
print(1.5 + 2)
print(3 * 1.5)
print(7.0 / 2)
print(2 ** 0.5)
print(float(3))
print(int(3.9))
print(type(float("2.5")))
var x: float = 1.25
print(x)
var n: number = 2.5
print(n)
print(1 == 1.0)
print(1.0 < 2)
"#;
        assert_eq!(
            run(source),
            "float\n3.5\n4.5\n3.5\n1.4142135623730951\n3.0\n3\nfloat\n1.25\n2.5\nTrue\nTrue\n"
        );
    }

    #[test]
    fn float_floor_div_and_mod_rejected() {
        assert!(run_err("print(1.5 // 2)").contains("int operands"));
        assert!(run_err("print(1.5 % 2)").contains("int operands"));
    }

    #[test]
    fn float_division_by_zero() {
        assert!(run_err("print(1.0 / 0)").contains("division by zero"));
    }

    #[test]
    fn float_type_annotation_rejects_int() {
        assert!(run_err("var x: float = 1").contains("type mismatch"));
    }

    #[test]
    fn math_stdlib_module() {
        let source = r#"
import math from "math"
print(math.PI > 3)
print(math.e > 2)
print(math.PHI > 1)
print(math.SQRT2 > 1)
print(math.abs(-5))
print(math.abs(-2.5))
print(math.floor(3.7))
print(math.ceil(3.2))
print(math.sqrt(9))
print(math.pow(2, 10))
print(math.gcd(12, 8))
print(math.lcm(4, 6))
print(math.factorial(5))
print(math.isqrt(16))
print(math.comb(5, 2))
print(math.perm(5, 2))
print(math.isnan(math.NAN))
print(math.isinf(math.INF))
print(math.isfinite(1))
print(math.sin(0))
print(math.cos(0))
print(math.degrees(math.PI) > 179)
"#;
        assert_eq!(
            run(source),
            "True\nTrue\nTrue\nTrue\n5\n2.5\n3.0\n4.0\n3.0\n1024.0\n4\n12\n120\n4\n10\n20\nTrue\nTrue\nTrue\n0.0\n1.0\nTrue\n"
        );
        assert!(run_err(
            r#"
import math from "math"
print(math.sqrt(-1))
"#
        )
        .contains("domain error"));
        assert!(run_err(
            r#"
import math from "math"
print(math.PI())
"#
        )
        .contains("cannot call"));
    }

    #[test]
    fn stats_stdlib_module() {
        let source = r#"
import stats from "stats"
var xs = [1, 2, 3, 4, 5]
print(stats.count(xs))
print(stats.mean(xs))
print(stats.median(xs))
print(stats.sum(xs))
print(stats.min(xs))
print(stats.max(xs))
print(stats.range(xs))
print(stats.pvar(xs))
print(stats.pstdev(xs) > 1.41)
print(stats.pstdev(xs) < 1.42)
var ys = [2, 4, 6, 8, 10]
print(stats.corr(xs, ys) > 0.999)
print(stats.spearman(xs, ys) > 0.999)
var lr = stats.linreg(xs, ys)
print(lr.slope)
print(lr.intercept)
print(lr.r2 > 0.999)
print(stats.normal_cdf(0) > 0.499)
print(stats.normal_cdf(0) < 0.501)
print(stats.normal_ppf(0.5))
print(stats.uniform_cdf(5, 0, 10))
var t = stats.ttest(xs, 3)
print(t.statistic)
print(t.pvalue > 0.9)
print(t.df)
var d = stats.describe(xs)
print(d.count)
print(d.median)
"#;
        assert_eq!(
            run(source),
            "5\n3.0\n3.0\n15.0\n1.0\n5.0\n4.0\n2.0\nTrue\nTrue\nTrue\nTrue\n2.0\n0.0\nTrue\nTrue\nTrue\n0.0\n0.5\n0.0\nTrue\n4.0\n5\n3.0\n"
        );
        assert!(run_err(
            r#"
import stats from "stats"
print(stats.mean([]))
"#
        )
        .contains("non-empty"));
        assert!(run_err(
            r#"
import stats from "stats"
print(stats.mean([1, "a"]))
"#
        )
        .contains("expected `int` or `float`"));
        assert!(run_err(
            r#"
import stats from "stats"
print(stats.mean)
"#
        )
        .contains("call it with `()`"));
    }

    #[test]
    fn time_stdlib_module() {
        let source = r#"
import time from "time"
var ts = time.parse("2020-01-15 14:30:45")
print(time.year(ts))
print(time.month(ts))
print(time.day(ts))
print(time.hour(ts))
print(time.minute(ts))
print(time.second(ts))
print(time.format(ts, "%Y-%m-%d"))
print(time.format(ts, "%H:%M:%S"))
var parts = time.local(ts)
print(parts.year)
print(parts.weekday)
print(parts.yday)
time.sleep(0)
print(type(time.now()))
print(type(time.monotonic()))
print(type(time.time()))
print(type(time.perf_counter()))
"#;
        assert_eq!(
            run(source),
            "2020\n1\n15\n14\n30\n45\n2020-01-15\n14:30:45\n2020\n2\n15\nfloat\nfloat\nfloat\nfloat\n"
        );
        // 2020-01-15 was a Wednesday → weekday 2 (Mon=0)
        assert!(run_err(
            r#"
import time from "time"
time.sleep(-1)
"#
        )
        .contains("seconds >= 0"));
    }

    #[test]
    fn read_statement_and_builtin() {
        let dir = std::env::temp_dir().join(format!("vanta_read_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        std::fs::write(dir.join("note.txt"), "hello file").unwrap();
        let main = write_module(
            &dir,
            "main.vnt",
            r#"
read "note.txt" as text
print(text)
var again: string = read("note.txt")
print(again)
print(type(again))
"#,
        );

        assert_eq!(run_file(&main), "hello file\nhello file\nstring\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_missing_file_errors() {
        let dir = std::env::temp_dir().join(format!("vanta_read_missing_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let main = write_module(
            &dir,
            "main.vnt",
            r#"
print(read("missing.txt"))
"#,
        );

        assert!(run_file_err(&main).contains("could not read"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn read_path_is_relative_to_script() {
        let dir = std::env::temp_dir().join(format!("vanta_read_rel_{}", std::process::id()));
        let nested = dir.join("nested");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&nested).unwrap();

        std::fs::write(nested.join("data.txt"), "from nested").unwrap();
        let main = write_module(
            &nested,
            "main.vnt",
            r#"
read "data.txt" as text
print(text)
"#,
        );

        assert_eq!(run_file(&main), "from nested\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn input_reads_line_with_prompt() {
        let source = r#"
var age: string = input("age? ")
print(age)
print(type(age))
"#;
        assert_eq!(run_with_input(source, "18\n"), "age? 18\nstring\n");
    }

    #[test]
    fn input_no_prompt() {
        let source = r#"
var line: string = input()
print(line)
"#;
        assert_eq!(run_with_input(source, "hello\n"), "hello\n");
    }

    #[test]
    fn input_strips_crlf() {
        let source = r#"
print(input())
"#;
        assert_eq!(run_with_input(source, "hi\r\n"), "hi\n");
    }

    #[test]
    fn input_eof_errors() {
        assert!(run_err_with_input("print(input())", "").contains("EOF while reading input"));
    }

    #[test]
    fn input_arity_and_prompt_type_errors() {
        assert!(run_err("input(1, 2)").contains("expected"));
        assert!(run_err(r#"input(1)"#).contains("string prompt"));
    }

    #[test]
    fn cannot_redefine_input_builtin() {
        assert!(run_err("func input() {}").contains("cannot redefine builtin"));
    }

    #[test]
    fn eval_returns_last_expression() {
        let source = r#"
print(eval("1 + 2"))
print(eval("1 + 2 * 3"))
"#;
        assert_eq!(run(source), "3\n7\n");
    }

    #[test]
    fn eval_shares_environment() {
        let source = r#"
var x = 10
eval("x = x + 1")
print(x)
"#;
        assert_eq!(run(source), "11\n");
    }

    #[test]
    fn eval_arity_and_type_errors() {
        assert!(run_err("eval()").contains("expected"));
        assert!(run_err(r#"eval("1", "2")"#).contains("expected"));
        assert!(run_err("eval(1)").contains("string"));
    }

    #[test]
    fn cannot_redefine_eval_builtin() {
        assert!(run_err("func eval() {}").contains("cannot redefine builtin"));
    }

    #[test]
    fn test_stdlib_soft_and_hard() {
        let source = r#"
import test from "test"
var ok = test.eq(1, 1)
print(ok.ok)
print(ok.message)
var bad = test.eq(1, 2)
print(bad.ok)
print(bad.message)
print(test.neq(1, 2).ok)
print(test.is_true(True).ok)
print(test.is_false(False).ok)
print(test.is_null(null).ok)
print(test.near(1.0, 1.01, 0.02).ok)
print(test.contains("abc", "b").ok)
print(test.contains([1, 2], 2).ok)
print(test.type_is(1, "int").ok)
test.assert(test.eq(2, 2))
test.assert(True)
print("hard-ok")
"#;
        assert_eq!(
            run(source),
            "True\n\nFalse\nexpected 2, got 1\nTrue\nTrue\nTrue\nTrue\nTrue\nTrue\nTrue\nTrue\nhard-ok\n"
        );

        let err = run_err(
            r#"
import test from "test"
test.assert(test.eq(1, 2))
"#,
        );
        assert!(err.contains("assertion failed"));
        assert!(err.contains("expected 2, got 1"));

        let err_bool = run_err(
            r#"
import test from "test"
test.assert(False)
"#,
        );
        assert!(err_bool.contains("assertion failed"));

        let err_fail = run_err(
            r#"
import test from "test"
test.fail("boom")
"#,
        );
        assert!(err_fail.contains("boom"));

        assert!(run_err(
            r#"
import test from "test"
print(test.near("a", 1, 0.1))
"#
        )
        .contains("expected number"));

        assert!(run_err(
            r#"
import test from "test"
print(test.contains(1, 2))
"#
        )
        .contains("expected string or array"));
    }

    #[test]
    fn graph_stdlib_savefig_and_clf() {
        let path = std::env::temp_dir().join("vanta_graph_test.png");
        let path_str = path.to_string_lossy().replace('\\', "\\\\");
        let source = format!(
            r##"
import graph from "graph"
graph.figure({{ title: "Test", width: 320, height: 240 }})
graph.plot([0, 1, 2, 3], [0, 1, 0, 1], {{ label: "wave", color: "b" }})
graph.scatter([0, 2], [0, 0], {{ color: "r", size: 3 }})
graph.title("Wave")
graph.xlabel("x")
graph.ylabel("y")
graph.grid(True)
graph.legend(True)
graph.savefig("{path_str}")
graph.clf()
graph.bar([0, 1, 2], [3, 1, 4], {{ color: "#2ca02c" }})
graph.hist([1, 2, 2, 3, 3, 3, 4], 4)
graph.pie([1, 2, 3], {{ labels: ["a", "b", "c"] }})
graph.subplot(1, 1, 1)
graph.close()
print("ok")
"##
        );
        assert_eq!(run(&source), "ok\n");
        assert!(path.is_file(), "expected PNG at {}", path.display());
        let meta = std::fs::metadata(&path).unwrap();
        assert!(meta.len() > 100, "PNG too small: {} bytes", meta.len());
        let _ = std::fs::remove_file(&path);

        assert!(run_err(
            r#"
import graph from "graph"
graph.plot([1, 2], [1])
"#
        )
        .contains("same length"));
        assert!(run_err(
            r#"
import graph from "graph"
graph.plot([1, 2])
graph.savefig("out.jpg")
"#
        )
        .contains(".png"));
        let _ = run(
            r#"
import graph from "graph"
graph.close()
"#,
        );
    }

    #[test]
    fn fs_stdlib_module() {
        let dir = std::env::temp_dir().join(format!("vanta_fs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let main = write_module(
            &dir,
            "main.vnt",
            r#"
import fs from "fs"
fs.create_folder("out")
fs.write("out/a.txt", "hello")
fs.append("out/a.txt", "!")
fs.create("out/b.txt", "x")
fs.update("out/b.txt", "y")
print(fs.read("out/a.txt"))
print(fs.read("out/b.txt"))
print(fs.list("out"))
print(fs.count("out"))
print(fs.exists("out/a.txt"))
print(fs.is_file("out/a.txt"))
print(fs.is_folder("out"))
fs.delete("out/b.txt")
print(fs.count("out"))
fs.delete_tree("out")
print(fs.exists("out"))
"#,
        );

        assert_eq!(
            run_file(&main),
            "hello!\ny\n[a.txt, b.txt]\n2\nTrue\nTrue\nTrue\n1\nFalse\n"
        );

        let err_create = write_module(
            &dir,
            "err_create.vnt",
            r#"
import fs from "fs"
fs.write("dup.txt", "one")
fs.create("dup.txt")
"#,
        );
        assert!(run_file_err(&err_create).contains("fs.create"));

        let err_list = write_module(
            &dir,
            "err_list.vnt",
            r#"
import fs from "fs"
fs.write("file.txt", "x")
print(fs.list("file.txt"))
"#,
        );
        assert!(run_file_err(&err_list).contains("not a folder"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn json_stdlib_module() {
        let source = r#"
import json from "json"
var data = json.parse("{\"name\": \"Ada\", \"n\": 1, \"ok\": true, \"xs\": [1, 2]}")
print(data.name)
print(data.n)
print(json.is_object(data))
print(json.is_array(data.xs))
print(json.is_number(data.n))
print(json.is_bool(data.ok))
print(json.is_string(data.name))
print(json.is_null(json.get(data, "missing")))
print(json.keys(data))
print(json.has(data, "name"))
print(json.get(data, "missing", "fallback"))
var updated = json.set(data, "n", 9)
print(updated.n)
print(json.stringify({a: 1, b: [True, null]}))
print(json.valid("{"))
print(json.valid("[]"))
var cloned = json.clone(data)
print(cloned.name)
"#;
        assert_eq!(
            run(source),
            "Ada\n1\nTrue\nTrue\nTrue\nTrue\nTrue\nTrue\n[n, name, ok, xs]\nTrue\nfallback\n9\n{\"a\":1,\"b\":[true,null]}\nFalse\nTrue\nAda\n"
        );
        assert!(run_err(
            r#"
import json from "json"
print(json.parse("{"))
"#
        )
        .contains("json.parse"));
        assert!(run_err(
            r#"
import json from "json"
print(json.keys(1))
"#
        )
        .contains("expected object"));
        let pretty = run(
            r#"
import json from "json"
print(json.stringify({a: 1}, 2))
"#,
        );
        assert!(pretty.contains('\n'));
        assert!(pretty.contains("\"a\""));
    }

    #[test]
    fn string_methods_split_replace_and_friends() {
        let source = r#"
print("a,b,c".split(","))
print("a,b".split(",")[0])
print("hi there".replace("hi", "hello"))
print("  x  ".trim().upper())
print("Hello".lower())
print("hello".contains("ell"))
print("hello".starts_with("he"))
print("hello".ends_with("lo"))
print("hi".list())
print("hi".list()[0])
"#;
        assert_eq!(
            run(source),
            "[a, b, c]\na\nhello there\nX\nhello\nTrue\nTrue\nTrue\n[h, i]\nh\n"
        );
    }

    #[test]
    fn string_methods_error_cases() {
        assert!(run_err(r#"print("a".foo())"#).contains("not a method on `string`"));
        assert!(run_err(r#"print("a,b".split(""))"#).contains("separator cannot be empty"));
        assert!(run_err(r#"print("a".split())"#).contains("expected 1 argument"));
        assert!(run_err(r#"print("a".replace("a"))"#).contains("expected 2 argument"));
        assert!(run_err(r#"print("a".split(1))"#).contains("expected string"));
        assert!(run_err(r#"print("a".upper(1))"#).contains("expected 0 argument"));
        assert!(run_err(r#"print("a".list(1))"#).contains("expected 0 argument"));
    }

    #[test]
    fn array_methods_query_and_transform() {
        let source = r#"
var xs = [1, 2, 3, 2]
print(xs.contains(2))
print(xs.contains(9))
print(xs.index(2))
print(xs.count(2))
print(xs.first())
print(xs.last())
print(xs.is_empty())
print([].is_empty())
print(xs.append(4))
print(xs.prepend(0))
print(xs.concat([4, 5]))
print(xs.slice(1))
print(xs.slice(1, 3))
print(xs.insert(1, 9))
print(xs.remove(2))
print(xs.remove_at(0))
print(xs.reverse())
print([3, 1, 2].sort())
print([1.5, 1, 2.0].sort())
print(["c", "a", "b"].sort())
print(["a", "b", "c"].join("-"))
print(xs)
"#;
        assert_eq!(
            run(source),
            "True\nFalse\n1\n2\n1\n2\nFalse\nTrue\n[1, 2, 3, 2, 4]\n[0, 1, 2, 3, 2]\n[1, 2, 3, 2, 4, 5]\n[2, 3, 2]\n[2, 3]\n[1, 9, 2, 3, 2]\n[1, 3, 2]\n[2, 3, 2]\n[2, 3, 2, 1]\n[1, 2, 3]\n[1, 1.5, 2.0]\n[a, b, c]\na-b-c\n[1, 2, 3, 2]\n"
        );
    }

    #[test]
    fn array_methods_error_cases() {
        assert!(run_err(r#"print([1].foo())"#).contains("not a method on `array`"));
        assert!(run_err(r#"print([].first())"#).contains("empty array"));
        assert!(run_err(r#"print([].last())"#).contains("empty array"));
        assert!(run_err(r#"print([1].index(2))"#).contains("not found"));
        assert!(run_err(r#"print([1].remove(2))"#).contains("not found"));
        assert!(run_err(r#"print([1].remove_at(1))"#).contains("out of range"));
        assert!(run_err(r#"print([1].insert(2, 0))"#).contains("out of range"));
        assert!(run_err(r#"print([1].slice(2))"#).contains("out of range"));
        assert!(run_err(r#"print([1, 2].slice(2, 1))"#).contains("greater than end"));
        assert!(run_err(r#"print([1].concat(2))"#).contains("expected array"));
        assert!(run_err(r#"print([1].join(1))"#).contains("expected string"));
        assert!(run_err(r#"print([1].append())"#).contains("expected 1 argument"));
        assert!(run_err(r#"print([True, 1].sort())"#).contains("requires int, float, or string"));
        assert!(run_err(r#"print([1, "a"].sort())"#).contains("cannot mix"));
    }
}
