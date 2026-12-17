use crate::ast::{
    ArrayElem, AssignOp, AssignTarget, BinaryOp, BindingPattern, BlueprintField, BlueprintMethod,
    BlueprintParent, CasePattern, DataBlueprintField, ExportStarKind, Expr, ForBinders, ImportKind,
    InterpPart, MatchArm, ObjectField, Param, Program, Span, Stmt, TryCatch, TypeExpr, Visibility,
};
use crate::error::{Result, VantaError};
use crate::lexer::Lexer;
use crate::parser::Parser;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::Receiver;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum MapKey {
    String(String),
    Int(i64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapKeyKind {
    String,
    Int,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    String(String),
    Number(i64),
    Float(f64),
    Bool(bool),
    Array(Vec<Value>),
    Tuple(Vec<Value>),
    Map {
        entries: HashMap<MapKey, Value>,
        key_kind: Option<MapKeyKind>,
    },
    Object {
        fields: HashMap<String, Value>,
        interface_name: Option<String>,
        blueprint_name: Option<String>,
    },
    Module(String),
    Function(Rc<FunctionObject>),
    /// Async result handle (thread-backed I/O or completed async call).
    Promise(Rc<RefCell<PromiseState>>),
    /// Runtime wrapper for values coerced to the `unknown` annotation (TS-like).
    Unknown(Box<Value>),
    Null,
}

/// Payload delivered from a worker thread (must be `Send`; converted to `Value` on await).
#[derive(Debug, Clone)]
pub enum PromiseRaw {
    Null,
    Fetch(crate::stdlib_fetch::FetchRaw),
}

#[derive(Debug)]
pub enum PromiseState {
    Pending(Receiver<std::result::Result<PromiseRaw, String>>),
    Ready(std::result::Result<Value, String>),
}

pub(crate) fn map_key_kind(key: &MapKey) -> MapKeyKind {
    match key {
        MapKey::String(_) => MapKeyKind::String,
        MapKey::Int(_) => MapKeyKind::Int,
    }
}

pub(crate) fn map_key_to_value(key: &MapKey) -> Value {
    match key {
        MapKey::String(s) => Value::String(s.clone()),
        MapKey::Int(n) => Value::Number(*n),
    }
}

pub(crate) fn value_to_map_key(value: &Value) -> Result<MapKey> {
    value.reject_unknown()?;
    match value {
        Value::String(s) => Ok(MapKey::String(s.clone())),
        Value::Number(n) => Ok(MapKey::Int(*n)),
        other => Err(VantaError::new(
            format!(
                "map key must be `string` or `int`, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn map_key_kind_name(kind: MapKeyKind) -> &'static str {
    match kind {
        MapKeyKind::String => "string",
        MapKeyKind::Int => "int",
    }
}

fn sorted_map_keys(entries: &HashMap<MapKey, Value>) -> Vec<MapKey> {
    let mut keys: Vec<_> = entries.keys().cloned().collect();
    keys.sort_by(|a, b| match (a, b) {
        (MapKey::Int(l), MapKey::Int(r)) => l.cmp(r),
        (MapKey::String(l), MapKey::String(r)) => l.cmp(r),
        (MapKey::Int(_), MapKey::String(_)) => std::cmp::Ordering::Less,
        (MapKey::String(_), MapKey::Int(_)) => std::cmp::Ordering::Greater,
    });
    keys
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

#[derive(Clone)]
pub struct FunctionObject {
    pub name: String,
    pub params: Vec<Param>,
    pub return_type: Option<TypeExpr>,
    pub body: Vec<Stmt>,
    pub is_async: bool,
    /// Shared local bindings captured when this closure was created.
    pub(crate) captured: HashMap<String, Rc<RefCell<Binding>>>,
    /// Blueprint name for private-member access when a lambda was created inside a method.
    pub(crate) captured_method_blueprint: Option<String>,
}

impl fmt::Debug for FunctionObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FunctionObject")
            .field("name", &self.name)
            .field("params", &self.params)
            .field("return_type", &self.return_type)
            .field("is_async", &self.is_async)
            .field("body", &self.body)
            .finish_non_exhaustive()
    }
}

impl PartialEq for FunctionObject {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
            && self.params == other.params
            && self.return_type == other.return_type
            && self.is_async == other.is_async
            && self.body == other.body
    }
}

impl FunctionObject {
    pub(crate) fn plain(
        name: String,
        params: Vec<Param>,
        return_type: Option<TypeExpr>,
        body: Vec<Stmt>,
    ) -> Self {
        Self {
            name,
            params,
            return_type,
            body,
            is_async: false,
            captured: HashMap::new(),
            captured_method_blueprint: None,
        }
    }
}

impl PartialEq for PromiseState {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (PromiseState::Ready(a), PromiseState::Ready(b)) => a == b,
            _ => false,
        }
    }
}

#[derive(Debug, Clone)]
struct InterfaceDef {
    free: bool,
    fields: Vec<(String, TypeExpr)>,
}

#[derive(Debug, Clone)]
struct EnumDef {
    /// Variant name → underlying value (string/number/bool/null).
    variants: HashMap<String, Value>,
}

#[derive(Debug, Clone)]
struct BlueprintFieldDef {
    visibility: Visibility,
    optional: bool,
    type_annotation: Option<TypeExpr>,
    initializer: Expr,
}

#[derive(Debug, Clone)]
struct BlueprintMethodDef {
    visibility: Visibility,
    function: Rc<FunctionObject>,
}

#[derive(Debug, Clone)]
struct BlueprintDef {
    is_data: bool,
    parent: Option<String>,
    inherit_private: bool,
    fields: Vec<(String, BlueprintFieldDef)>,
    methods: HashMap<String, BlueprintMethodDef>,
    /// Own data-field specs for data blueprints (used when children build ctors).
    data_fields: Vec<DataBlueprintField>,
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
            Value::Map { entries, .. } => {
                let keys = sorted_map_keys(entries);
                let inner = keys
                    .iter()
                    .map(|k| {
                        format!(
                            "{}: {}",
                            map_key_to_value(k).display(),
                            entries.get(k).unwrap().display()
                        )
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("map {{{inner}}}")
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
            Value::Promise(_) => "<promise>".to_string(),
            Value::Unknown(inner) => inner.display(),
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
            Value::Map { entries, key_kind } => {
                let key_name = match key_kind {
                    Some(kind) => map_key_kind_name(*kind).to_string(),
                    None => "any".to_string(),
                };
                let value_name = if entries.is_empty() {
                    "any".to_string()
                } else {
                    let mut names: Vec<_> =
                        entries.values().map(Value::type_name).collect();
                    names.sort();
                    names.dedup();
                    if names.len() == 1 {
                        names[0].clone()
                    } else {
                        "any".to_string()
                    }
                };
                format!("map[{key_name}, {value_name}]")
            }
            Value::Object {
                fields,
                interface_name,
                blueprint_name,
            } => {
                if let Some(name) = blueprint_name {
                    name.clone()
                } else if let Some(name) = interface_name {
                    name.clone()
                } else {
                    let mut keys: Vec<_> = fields.keys().cloned().collect();
                    keys.sort();
                    format!("{{{}}}", keys.join(", "))
                }
            }
            Value::Module(_) => "module".to_string(),
            Value::Function(_) => "function".to_string(),
            Value::Promise(_) => "promise".to_string(),
            Value::Unknown(_) => "unknown".to_string(),
            Value::Null => "null".to_string(),
        }
    }

    /// Dynamic kind for `type()`, peeling `unknown` wrappers (TS `typeof` behavior).
    pub(crate) fn runtime_type_name(&self) -> String {
        match self {
            Value::Unknown(inner) => inner.runtime_type_name(),
            other => other.type_name(),
        }
    }

    fn peel_unknown(&self) -> &Value {
        match self {
            Value::Unknown(inner) => inner.peel_unknown(),
            other => other,
        }
    }

    fn wrap_unknown(self) -> Value {
        match self {
            Value::Unknown(_) => self,
            other => Value::Unknown(Box::new(other)),
        }
    }

    fn unwrap_unknown(self) -> Value {
        match self {
            Value::Unknown(inner) => inner.unwrap_unknown(),
            other => other,
        }
    }

    fn reject_unknown(&self) -> Result<()> {
        if matches!(self, Value::Unknown(_)) {
            Err(VantaError::new(
                "cannot use value of type `unknown` without assigning through `any`",
                1,
                1,
            ))
        } else {
            Ok(())
        }
    }

    pub(crate) fn promise_from_receiver(
        rx: Receiver<std::result::Result<PromiseRaw, String>>,
    ) -> Value {
        Value::Promise(Rc::new(RefCell::new(PromiseState::Pending(rx))))
    }

    pub(crate) fn promise_ready(value: Value) -> Value {
        Value::Promise(Rc::new(RefCell::new(PromiseState::Ready(Ok(value)))))
    }

    fn promise_raw_to_value(raw: PromiseRaw) -> Value {
        match raw {
            PromiseRaw::Null => Value::Null,
            PromiseRaw::Fetch(raw) => crate::stdlib_fetch::fetch_raw_to_value(raw),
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
pub(crate) struct Binding {
    value: Value,
    mutable: bool,
    declared_type: Option<TypeExpr>,
}

type LocalEnv = HashMap<String, Rc<RefCell<Binding>>>;

enum SavedBinding {
    Local(Option<Rc<RefCell<Binding>>>),
    Global(Option<Binding>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportFilter {
    None,
    All,
    Funcs,
    Vars,
    Interfaces,
    Types,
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
    Game,
    Chess,
    Graph,
    Rest,
    Sqlite,
    Fs,
    Stats,
    Os,
    Path,
    Regex,
    Csv,
    Base64,
    Hash,
    Uuid,
    Color,
    Crypto,
    Compress,
    Image,
    Audio,
}

#[derive(Debug, Clone)]
struct ModuleData {
    functions: HashMap<String, Rc<FunctionObject>>,
    globals: HashMap<String, Binding>,
    interfaces: HashMap<String, InterfaceDef>,
    type_aliases: HashMap<String, TypeExpr>,
    export_filter: ExportFilter,
    explicit_exports: HashSet<String>,
    explicit_interface_exports: HashSet<String>,
    explicit_type_exports: HashSet<String>,
    status: ModuleStatus,
    native: Option<NativeModule>,
}

impl ModuleData {
    fn empty(status: ModuleStatus, native: Option<NativeModule>) -> Self {
        Self {
            functions: HashMap::new(),
            globals: HashMap::new(),
            interfaces: HashMap::new(),
            type_aliases: HashMap::new(),
            export_filter: ExportFilter::None,
            explicit_exports: HashSet::new(),
            explicit_interface_exports: HashSet::new(),
            explicit_type_exports: HashSet::new(),
            status,
            native,
        }
    }

    fn loading() -> Self {
        Self::empty(ModuleStatus::Loading, None)
    }

    fn native_module(exports: HashSet<String>, native: NativeModule) -> Self {
        let mut module = Self::empty(ModuleStatus::Ready, Some(native));
        module.explicit_exports = exports;
        module
    }

    fn native_random() -> Self {
        Self::native_module(
            crate::stdlib_random::random_export_set(),
            NativeModule::Random,
        )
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
                    declared_type: None,
                },
            );
        }
        let mut module = Self::native_module(
            crate::stdlib_math::math_export_set(),
            NativeModule::Math,
        );
        module.globals = globals;
        module
    }

    fn native_time() -> Self {
        Self::native_module(
            crate::stdlib_time::time_export_set(),
            NativeModule::Time,
        )
    }

    fn native_json() -> Self {
        Self::native_module(
            crate::stdlib_json::json_export_set(),
            NativeModule::Json,
        )
    }

    fn native_fetch() -> Self {
        Self::native_module(
            crate::stdlib_fetch::fetch_export_set(),
            NativeModule::Fetch,
        )
    }

    fn native_test() -> Self {
        Self::native_module(
            crate::stdlib_test::test_export_set(),
            NativeModule::Test,
        )
    }

    fn native_gui() -> Self {
        Self::native_module(
            crate::stdlib_gui::gui_export_set(),
            NativeModule::Gui,
        )
    }

    fn native_game() -> Self {
        Self::native_module(
            crate::stdlib_game::game_export_set(),
            NativeModule::Game,
        )
    }

    fn native_chess() -> Self {
        Self::native_module(
            crate::stdlib_chess::chess_export_set(),
            NativeModule::Chess,
        )
    }

    fn native_graph() -> Self {
        Self::native_module(
            crate::stdlib_graph::graph_export_set(),
            NativeModule::Graph,
        )
    }

    fn native_rest() -> Self {
        Self::native_module(
            crate::stdlib_rest::rest_export_set(),
            NativeModule::Rest,
        )
    }

    fn native_sqlite() -> Self {
        Self::native_module(
            crate::stdlib_sqlite::sqlite_export_set(),
            NativeModule::Sqlite,
        )
    }

    fn native_fs() -> Self {
        Self::native_module(
            crate::stdlib_fs::fs_export_set(),
            NativeModule::Fs,
        )
    }

    fn native_stats() -> Self {
        Self::native_module(
            crate::stdlib_stats::stats_export_set(),
            NativeModule::Stats,
        )
    }

    fn native_os() -> Self {
        Self::native_module(
            crate::stdlib_os::os_export_set(),
            NativeModule::Os,
        )
    }

    fn native_path() -> Self {
        Self::native_module(
            crate::stdlib_path::path_export_set(),
            NativeModule::Path,
        )
    }

    fn native_regex() -> Self {
        Self::native_module(
            crate::stdlib_regex::regex_export_set(),
            NativeModule::Regex,
        )
    }

    fn native_csv() -> Self {
        Self::native_module(
            crate::stdlib_csv::csv_export_set(),
            NativeModule::Csv,
        )
    }

    fn native_base64() -> Self {
        Self::native_module(
            crate::stdlib_base64::base64_export_set(),
            NativeModule::Base64,
        )
    }

    fn native_hash() -> Self {
        Self::native_module(
            crate::stdlib_hash::hash_export_set(),
            NativeModule::Hash,
        )
    }

    fn native_uuid() -> Self {
        Self::native_module(
            crate::stdlib_uuid::uuid_export_set(),
            NativeModule::Uuid,
        )
    }

    fn native_color() -> Self {
        Self::native_module(
            crate::stdlib_color::color_export_set(),
            NativeModule::Color,
        )
    }

    fn native_crypto() -> Self {
        Self::native_module(
            crate::stdlib_crypto::crypto_export_set(),
            NativeModule::Crypto,
        )
    }

    fn native_compress() -> Self {
        Self::native_module(
            crate::stdlib_compress::compress_export_set(),
            NativeModule::Compress,
        )
    }

    fn native_image() -> Self {
        Self::native_module(
            crate::stdlib_image::image_export_set(),
            NativeModule::Image,
        )
    }

    fn native_audio() -> Self {
        Self::native_module(
            crate::stdlib_audio::audio_export_set(),
            NativeModule::Audio,
        )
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
    locals: LocalEnv,
    interfaces: HashMap<String, InterfaceDef>,
    blueprints: HashMap<String, BlueprintDef>,
    enums: HashMap<String, EnumDef>,
    type_aliases: HashMap<String, TypeExpr>,
    /// Blueprint name whose method body is currently executing (for private access).
    method_blueprint: Option<String>,
    rng: Rc<RefCell<crate::stdlib_random::Rng>>,
    /// Script argv after the `.vnt` path (for `os.args()`).
    script_args: Rc<Vec<String>>,
    function_depth: usize,
    loop_depth: usize,
    file_path: PathBuf,
    module_key: String,
    modules: Rc<RefCell<ModuleCache>>,
    export_filter: ExportFilter,
    explicit_exports: HashSet<String>,
    explicit_interface_exports: HashSet<String>,
    explicit_type_exports: HashSet<String>,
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

    pub fn with_writer_path_and_args(out: W, file_path: PathBuf, args: Vec<String>) -> Self {
        let mut interp = Self::with_io_and_path(out, default_stdin(), file_path);
        interp.script_args = Rc::new(args);
        interp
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
            blueprints: HashMap::new(),
            enums: HashMap::new(),
            type_aliases: HashMap::new(),
            method_blueprint: None,
            rng: Rc::new(RefCell::new(crate::stdlib_random::Rng::default())),
            script_args: Rc::new(Vec::new()),
            function_depth: 0,
            loop_depth: 0,
            file_path,
            module_key,
            modules: Rc::new(RefCell::new(ModuleCache::default())),
            export_filter: ExportFilter::None,
            explicit_exports: HashSet::new(),
            explicit_interface_exports: HashSet::new(),
            explicit_type_exports: HashSet::new(),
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
                declared_type: None,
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

        self.finalize_module()?;
        Ok(())
    }

    fn finalize_module(&mut self) -> Result<()> {
        self.validate_exported_type_dependencies()?;
        let mut cache = self.modules.borrow_mut();
        let module = cache
            .modules
            .entry(self.module_key.clone())
            .or_insert_with(ModuleData::loading);
        module.functions = self.functions.clone();
        module.globals = self.globals.clone();
        module.interfaces = self.interfaces.clone();
        module.type_aliases = self.type_aliases.clone();
        module.export_filter = self.export_filter;
        module.explicit_exports = self.explicit_exports.clone();
        module.explicit_interface_exports = self.explicit_interface_exports.clone();
        module.explicit_type_exports = self.explicit_type_exports.clone();
        module.status = ModuleStatus::Ready;
        Ok(())
    }

    fn exec_stmt(&mut self, stmt: &Stmt) -> ExecResult {
        match stmt {
            Stmt::Expr(expr) => {
                self.eval_expr(expr)?;
                Ok(Flow::None)
            }
            Stmt::Var {
                pattern,
                mutable,
                type_annotation,
                initializer,
                exported,
                global,
                ..
            } => {
                let mut value = self.eval_expr(initializer)?;
                if let Some(expected) = type_annotation {
                    let name = match pattern {
                        BindingPattern::Name(n) => n.as_str(),
                        _ => "value",
                    };
                    value = self.coerce_to_type(name, expected, value)?;
                }
                self.bind_pattern(
                    pattern,
                    value,
                    *mutable,
                    *exported,
                    *global,
                    type_annotation.clone(),
                )?;
                Ok(Flow::None)
            }
            Stmt::TypeAlias {
                name,
                ty,
                exported,
            } => {
                self.register_type_alias(name, ty)?;
                if *exported {
                    self.explicit_type_exports.insert(name.clone());
                }
                Ok(Flow::None)
            }
            Stmt::Assign {
                target,
                op,
                value,
                ..
            } => {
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
                        self.eval_binary_op(binary_op, &current, &rhs, None, None)?
                    }
                };
                self.assign_to_target(target, evaluated)?;
                Ok(Flow::None)
            }
            Stmt::GlobalModify { name, value, .. } => {
                let rhs = self.eval_expr(value)?;
                self.assign_global(name, rhs)?;
                Ok(Flow::None)
            }
            Stmt::Interface {
                name,
                free,
                fields,
                exported,
            } => {
                if self.interfaces.contains_key(name) {
                    return Err(VantaError::new(
                        format!("interface `{name}` is already defined"),
                        1,
                        1,
                    ));
                }
                if self.blueprints.contains_key(name) {
                    return Err(VantaError::new(
                        format!("cannot redefine blueprint `{name}` as interface"),
                        1,
                        1,
                    ));
                }
                if self.enums.contains_key(name) {
                    return Err(VantaError::new(
                        format!("cannot redefine enum `{name}` as interface"),
                        1,
                        1,
                    ));
                }
                if is_builtin_type_name(name) {
                    return Err(VantaError::new(
                        format!("cannot redefine builtin type `{name}` as interface"),
                        1,
                        1,
                    ));
                }
                if self.type_aliases.contains_key(name) {
                    return Err(VantaError::new(
                        format!("cannot redefine type alias `{name}` as interface"),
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
                if *exported {
                    self.explicit_interface_exports.insert(name.clone());
                }
                Ok(Flow::None)
            }
            Stmt::Blueprint {
                name,
                parent,
                fields,
                methods,
            } => {
                self.register_blueprint(name, parent.as_ref(), fields, methods, false)?;
                Ok(Flow::None)
            }
            Stmt::DataBlueprint {
                name,
                parent,
                fields,
            } => {
                self.register_data_blueprint(name, parent.as_ref(), fields)?;
                Ok(Flow::None)
            }
            Stmt::Enum { name, variants } => {
                self.register_enum(name, variants)?;
                Ok(Flow::None)
            }
            Stmt::For {
                binders,
                iterable,
                body,
            } => self.exec_for(binders, iterable, body),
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
            Stmt::Return { value, .. } => {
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
                is_async,
                ..
            } => {
                if is_builtin_name(name) {
                    return Err(VantaError::new(
                        format!("cannot redefine builtin function `{name}`"),
                        1,
                        1,
                    ));
                }
                if self.blueprints.contains_key(name) {
                    return Err(VantaError::new(
                        format!("cannot redefine blueprint `{name}` as function"),
                        1,
                        1,
                    ));
                }
                if self.enums.contains_key(name) {
                    return Err(VantaError::new(
                        format!("cannot redefine enum `{name}` as function"),
                        1,
                        1,
                    ));
                }
                let (captured, captured_method_blueprint) = if self.function_depth > 0 {
                    (self.locals.clone(), self.method_blueprint.clone())
                } else {
                    (HashMap::new(), None)
                };
                let function = Rc::new(FunctionObject {
                    name: name.clone(),
                    params: params.clone(),
                    return_type: return_type.clone(),
                    body: body.clone(),
                    is_async: *is_async,
                    captured,
                    captured_method_blueprint,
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
                    ExportStarKind::Interfaces => ExportFilter::Interfaces,
                    ExportStarKind::Types => ExportFilter::Types,
                };
                Ok(Flow::None)
            }
            Stmt::ExportName(name) => {
                let is_value =
                    self.functions.contains_key(name) || self.globals.contains_key(name);
                if is_value {
                    self.explicit_exports.insert(name.clone());
                    return Ok(Flow::None);
                }
                if self.interfaces.contains_key(name) {
                    self.explicit_interface_exports.insert(name.clone());
                    return Ok(Flow::None);
                }
                if self.type_aliases.contains_key(name) {
                    self.explicit_type_exports.insert(name.clone());
                    return Ok(Flow::None);
                }
                Err(VantaError::new(
                    format!("cannot export undefined name `{name}`"),
                    1,
                    1,
                ))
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
        binders: &ForBinders,
        iterable: &Expr,
        body: &[Stmt],
    ) -> ExecResult {
        let collection = self.eval_expr(iterable)?;

        if let Value::Map { entries, .. } = &collection {
            let keys = sorted_map_keys(entries);
            self.loop_depth += 1;
            let result = (|| {
                for key in keys {
                    let key_value = map_key_to_value(&key);
                    match binders {
                        ForBinders::IndexItem { index, item } => {
                            let value = entries.get(&key).cloned().unwrap();
                            self.declare(index.clone(), key_value, true)?;
                            self.declare(item.clone(), value, true)?;
                        }
                        ForBinders::Item(name) => {
                            self.declare(name.clone(), key_value, true)?;
                        }
                        ForBinders::Destructure(pattern) => {
                            // For maps, single binder is the key; destructure the key value.
                            self.bind_pattern(pattern, key_value, true, false, false, None)?;
                        }
                    }
                    match self.exec_block(body)? {
                        Flow::None | Flow::Continue => {}
                        Flow::Break => break,
                        Flow::Return(value) => return Ok(Flow::Return(value)),
                    }
                }
                Ok(Flow::None)
            })();
            self.loop_depth -= 1;
            return result;
        }

        let items = self.collect_iterable(collection)?;

        self.loop_depth += 1;
        let result = (|| {
            for (index, item) in items.into_iter().enumerate() {
                match binders {
                    ForBinders::IndexItem {
                        index: index_name,
                        item: item_name,
                    } => {
                        self.declare(index_name.clone(), Value::Number(index as i64), true)?;
                        self.declare(item_name.clone(), item, true)?;
                    }
                    ForBinders::Item(name) => {
                        self.declare(name.clone(), item, true)?;
                    }
                    ForBinders::Destructure(pattern) => {
                        self.bind_pattern(pattern, item, true, false, false, None)?;
                    }
                }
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

    fn bind_pattern(
        &mut self,
        pattern: &BindingPattern,
        value: Value,
        mutable: bool,
        exported: bool,
        global: bool,
        // Only applied to a top-level `Name` pattern (simple `var x: T = …`).
        declared_type: Option<TypeExpr>,
    ) -> Result<()> {
        match pattern {
            BindingPattern::Name(name) => {
                self.declare_with_type(name.clone(), value, mutable, declared_type, global)?;
                if exported {
                    self.explicit_exports.insert(name.clone());
                }
                Ok(())
            }
            BindingPattern::Tuple(parts) => {
                let items = match value {
                    Value::Array(items) | Value::Tuple(items) => items,
                    other => {
                        return Err(VantaError::new(
                            format!(
                                "cannot destructure `{}` as a positional pattern",
                                other.type_name()
                            ),
                            1,
                            1,
                        ));
                    }
                };
                if items.len() != parts.len() {
                    return Err(VantaError::new(
                        format!(
                            "positional pattern expects {} value(s), got {}",
                            parts.len(),
                            items.len()
                        ),
                        1,
                        1,
                    ));
                }
                for (part, item) in parts.iter().zip(items.into_iter()) {
                    self.bind_pattern(part, item, mutable, exported, global, None)?;
                }
                Ok(())
            }
            BindingPattern::Object(fields) => {
                let obj_fields = match value {
                    Value::Object { fields, .. } => fields,
                    other => {
                        return Err(VantaError::new(
                            format!(
                                "cannot destructure `{}` as an object pattern",
                                other.type_name()
                            ),
                            1,
                            1,
                        ));
                    }
                };
                for (field, part) in fields {
                    let item = obj_fields.get(field).cloned().ok_or_else(|| {
                        VantaError::new(format!("object has no field `{field}`"), 1, 1)
                    })?;
                    self.bind_pattern(part, item, mutable, exported, global, None)?;
                }
                Ok(())
            }
        }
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
                        blueprint_name: None,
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
    ) -> Vec<(String, SavedBinding)> {
        let mut saved = Vec::new();
        for name in names {
            let previous = if self.function_depth > 0 {
                SavedBinding::Local(self.locals.get(name).cloned())
            } else {
                SavedBinding::Global(self.globals.get(name).cloned())
            };
            saved.push((name.clone(), previous));
        }
        saved
    }

    fn restore_bindings(&mut self, saved: Vec<(String, SavedBinding)>) {
        for (name, previous) in saved {
            match previous {
                SavedBinding::Local(slot) => match slot {
                    Some(binding) => {
                        self.locals.insert(name, binding);
                    }
                    None => {
                        self.locals.remove(&name);
                    }
                },
                SavedBinding::Global(slot) => match slot {
                    Some(binding) => {
                        self.globals.insert(name, binding);
                    }
                    None => {
                        self.globals.remove(&name);
                    }
                },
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
            CasePattern::Object { fields } => {
                if values.len() != 1 {
                    return Ok(false);
                }
                let Value::Object {
                    fields: obj_fields, ..
                } = &values[0]
                else {
                    return Ok(false);
                };
                for (field, element) in fields {
                    let Some(value) = obj_fields.get(field) else {
                        return Ok(false);
                    };
                    let mut nested = HashMap::new();
                    if !self.pattern_matches(element, std::slice::from_ref(value), &mut nested)? {
                        return Ok(false);
                    }
                    for (name, captured) in nested {
                        captures.insert(name, captured);
                    }
                }
                Ok(true)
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

    fn register_blueprint(
        &mut self,
        name: &str,
        parent: Option<&BlueprintParent>,
        fields: &[BlueprintField],
        methods: &[BlueprintMethod],
        is_data: bool,
    ) -> Result<()> {
        self.ensure_blueprint_name_available(name)?;

        let (parent_name, inherit_private) =
            self.resolve_blueprint_parent(name, parent, /*require_data_parent*/ false)?;

        // Own fields must not collide with ancestor fields.
        if let Some(ref pname) = parent_name {
            let ancestors = self.blueprint_chain_root_to_leaf(pname)?;
            for field in fields {
                for ancestor in &ancestors {
                    if let Some(bp) = self.blueprints.get(ancestor) {
                        if bp.fields.iter().any(|(n, _)| n == &field.name) {
                            return Err(VantaError::new(
                                format!(
                                    "blueprint `{name}` redeclares field `{}` from ancestor `{ancestor}`",
                                    field.name
                                ),
                                1,
                                1,
                            ));
                        }
                    }
                }
            }
        }

        let mut field_defs = Vec::with_capacity(fields.len());
        for field in fields {
            field_defs.push((
                field.name.clone(),
                BlueprintFieldDef {
                    visibility: field.visibility,
                    optional: false,
                    type_annotation: field.type_annotation.clone(),
                    initializer: field.initializer.clone(),
                },
            ));
        }

        let mut method_defs = HashMap::new();
        for method in methods {
            let function = Rc::new(FunctionObject::plain(
                format!("{name}.{}", method.name),
                method.params.clone(),
                method.return_type.clone(),
                method.body.clone(),
            ));
            method_defs.insert(
                method.name.clone(),
                BlueprintMethodDef {
                    visibility: method.visibility,
                    function,
                },
            );
        }

        self.blueprints.insert(
            name.to_string(),
            BlueprintDef {
                is_data,
                parent: parent_name,
                inherit_private,
                fields: field_defs,
                methods: method_defs,
                data_fields: Vec::new(),
            },
        );
        Ok(())
    }

    fn register_data_blueprint(
        &mut self,
        name: &str,
        parent: Option<&BlueprintParent>,
        fields: &[DataBlueprintField],
    ) -> Result<()> {
        self.ensure_blueprint_name_available(name)?;

        let (parent_name, inherit_private) =
            self.resolve_blueprint_parent(name, parent, /*require_data_parent*/ true)?;

        if let Some(ref pname) = parent_name {
            let ancestors = self.blueprint_chain_root_to_leaf(pname)?;
            for field in fields {
                for ancestor in &ancestors {
                    if let Some(bp) = self.blueprints.get(ancestor) {
                        if bp.fields.iter().any(|(n, _)| n == &field.name) {
                            return Err(VantaError::new(
                                format!(
                                    "data blueprint `{name}` redeclares field `{}` from ancestor `{ancestor}`",
                                    field.name
                                ),
                                1,
                                1,
                            ));
                        }
                    }
                }
            }
        }

        // Collect ancestor data fields (root → parent) for ctor params / super args.
        let mut ancestor_data_fields: Vec<DataBlueprintField> = Vec::new();
        if let Some(ref pname) = parent_name {
            let chain = self.blueprint_chain_root_to_leaf(pname)?;
            for ancestor in &chain {
                let bp = self.blueprints.get(ancestor).ok_or_else(|| {
                    VantaError::new(format!("undefined blueprint `{ancestor}`"), 1, 1)
                })?;
                if !bp.is_data {
                    return Err(VantaError::new(
                        format!(
                            "data blueprint `{name}` can only inherit from a data blueprint (`{ancestor}` is not data)"
                        ),
                        1,
                        1,
                    ));
                }
                ancestor_data_fields.extend(bp.data_fields.clone());
            }
        }

        let mut ctor_params = Vec::new();
        ctor_params.push(Param {
            name: "this".to_string(),
            type_annotation: None,
            optional: false,
            variadic: false,
            default: None,
        });
        for field in ancestor_data_fields.iter().chain(fields.iter()) {
            ctor_params.push(Param {
                name: field.name.clone(),
                type_annotation: Some(field.type_annotation.clone()),
                optional: field.optional,
                variadic: false,
                default: None,
            });
        }

        // Validate combined optional ordering (skip leading `this`).
        let mut seen_optional = false;
        for param in ctor_params.iter().skip(1) {
            if param.optional {
                seen_optional = true;
            } else if seen_optional {
                return Err(VantaError::new(
                    format!(
                        "required parameter `{}` cannot follow an optional parameter in data blueprint `{name}` constructor",
                        param.name
                    ),
                    1,
                    1,
                ));
            }
        }

        let mut body = Vec::new();
        if parent_name.is_some() {
            let mut super_args = vec![Expr::Identifier("this".into())];
            for field in &ancestor_data_fields {
                super_args.push(Expr::Identifier(field.name.clone()));
            }
            body.push(Stmt::Expr(Expr::SuperCall {
                method: None,
                args: super_args,
            }));
        }
        for field in fields {
            body.push(Stmt::Assign {
                target: AssignTarget::Member {
                    object: Expr::Identifier("this".into()),
                    field: field.name.clone(),
                },
                op: AssignOp::Assign,
                value: Expr::Identifier(field.name.clone()),
                span: Span::at(1, 1),
            });
        }

        let mut field_defs = Vec::with_capacity(fields.len());
        for field in fields {
            let visibility = if field.public {
                Visibility::Public
            } else {
                Visibility::Private
            };
            field_defs.push((
                field.name.clone(),
                BlueprintFieldDef {
                    visibility,
                    optional: field.optional,
                    type_annotation: Some(field.type_annotation.clone()),
                    initializer: Expr::Null,
                },
            ));
        }

        let constructor = Rc::new(FunctionObject::plain(
            format!("{name}.constructor"),
            ctor_params,
            None,
            body,
        ));
        let mut method_defs = HashMap::new();
        method_defs.insert(
            "constructor".to_string(),
            BlueprintMethodDef {
                visibility: Visibility::Public,
                function: constructor,
            },
        );

        self.blueprints.insert(
            name.to_string(),
            BlueprintDef {
                is_data: true,
                parent: parent_name,
                inherit_private,
                fields: field_defs,
                methods: method_defs,
                data_fields: fields.to_vec(),
            },
        );
        Ok(())
    }

    fn ensure_blueprint_name_available(&self, name: &str) -> Result<()> {
        if self.blueprints.contains_key(name) {
            return Err(VantaError::new(
                format!("blueprint `{name}` is already defined"),
                1,
                1,
            ));
        }
        if self.interfaces.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine interface `{name}` as blueprint"),
                1,
                1,
            ));
        }
        if self.enums.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine enum `{name}` as blueprint"),
                1,
                1,
            ));
        }
        if self.functions.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine function `{name}` as blueprint"),
                1,
                1,
            ));
        }
        if is_builtin_name(name) || is_builtin_type_name(name) {
            return Err(VantaError::new(
                format!("cannot redefine builtin `{name}` as blueprint"),
                1,
                1,
            ));
        }
        if self.type_aliases.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine type alias `{name}` as blueprint"),
                1,
                1,
            ));
        }
        Ok(())
    }

    fn register_enum(&mut self, name: &str, variants: &[crate::ast::EnumVariant]) -> Result<()> {
        if self.enums.contains_key(name) {
            return Err(VantaError::new(
                format!("enum `{name}` is already defined"),
                1,
                1,
            ));
        }
        if self.interfaces.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine interface `{name}` as enum"),
                1,
                1,
            ));
        }
        if self.blueprints.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine blueprint `{name}` as enum"),
                1,
                1,
            ));
        }
        if self.type_aliases.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine type alias `{name}` as enum"),
                1,
                1,
            ));
        }
        if self.functions.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine function `{name}` as enum"),
                1,
                1,
            ));
        }
        if is_builtin_name(name) || is_builtin_type_name(name) {
            return Err(VantaError::new(
                format!("cannot redefine builtin `{name}` as enum"),
                1,
                1,
            ));
        }
        if self.globals.contains_key(name) || self.locals.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine variable `{name}` as enum"),
                1,
                1,
            ));
        }

        let mut variant_map = HashMap::new();
        let mut fields = HashMap::new();
        for variant in variants {
            let value = match &variant.value {
                None => Value::String(variant.name.clone()),
                Some(expr) => self.eval_expr(expr)?,
            };
            variant_map.insert(variant.name.clone(), value.clone());
            fields.insert(variant.name.clone(), value);
        }

        self.enums.insert(
            name.to_string(),
            EnumDef {
                variants: variant_map,
            },
        );
        // Const object so `Color.Red` works and `Color.Red = …` is rejected.
        self.declare(
            name.to_string(),
            Value::Object {
                fields,
                interface_name: None,
                blueprint_name: None,
            },
            false,
        )?;
        Ok(())
    }

    fn register_type_alias(&mut self, name: &str, ty: &TypeExpr) -> Result<()> {
        if is_builtin_type_name(name) || is_builtin_name(name) {
            return Err(VantaError::new(
                format!("cannot redefine builtin `{name}` as type alias"),
                1,
                1,
            ));
        }
        if self.type_aliases.contains_key(name) {
            return Err(VantaError::new(
                format!("type alias `{name}` is already defined"),
                1,
                1,
            ));
        }
        if self.interfaces.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine interface `{name}` as type alias"),
                1,
                1,
            ));
        }
        if self.enums.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine enum `{name}` as type alias"),
                1,
                1,
            ));
        }
        if self.blueprints.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine blueprint `{name}` as type alias"),
                1,
                1,
            ));
        }
        // Detect cycles in the alias being defined.
        self.type_aliases.insert(name.to_string(), ty.clone());
        if let Err(err) = self.resolve_type(ty) {
            self.type_aliases.remove(name);
            return Err(err);
        }
        Ok(())
    }

    fn resolve_type(&self, ty: &TypeExpr) -> Result<TypeExpr> {
        self.resolve_type_inner(ty, &mut HashSet::new())
    }

    fn resolve_type_inner(
        &self,
        ty: &TypeExpr,
        stack: &mut HashSet<String>,
    ) -> Result<TypeExpr> {
        match ty {
            TypeExpr::Named(name) => {
                if let Some(aliased) = self.type_aliases.get(name) {
                    if !stack.insert(name.clone()) {
                        return Err(VantaError::new(
                            format!("cyclic type alias involving `{name}`"),
                            1,
                            1,
                        ));
                    }
                    let resolved = self.resolve_type_inner(aliased, stack)?;
                    stack.remove(name);
                    Ok(resolved)
                } else {
                    Ok(TypeExpr::Named(name.clone()))
                }
            }
            TypeExpr::Array(inner) => Ok(TypeExpr::Array(Box::new(
                self.resolve_type_inner(inner, stack)?,
            ))),
            TypeExpr::Map { key, value } => Ok(TypeExpr::Map {
                key: Box::new(self.resolve_type_inner(key, stack)?),
                value: Box::new(self.resolve_type_inner(value, stack)?),
            }),
            TypeExpr::Tuple(parts) => {
                let mut out = Vec::with_capacity(parts.len());
                for part in parts {
                    out.push(self.resolve_type_inner(part, stack)?);
                }
                Ok(TypeExpr::Tuple(out))
            }
            TypeExpr::Union(parts) => {
                let mut out = Vec::with_capacity(parts.len());
                for part in parts {
                    out.push(self.resolve_type_inner(part, stack)?);
                }
                Ok(TypeExpr::Union(out))
            }
        }
    }

    fn resolve_blueprint_parent(
        &self,
        name: &str,
        parent: Option<&BlueprintParent>,
        require_data_parent: bool,
    ) -> Result<(Option<String>, bool)> {
        let Some(parent) = parent else {
            return Ok((None, false));
        };
        let Some(parent_bp) = self.blueprints.get(&parent.name) else {
            return Err(VantaError::new(
                format!("unknown parent blueprint `{}`", parent.name),
                1,
                1,
            ));
        };
        if require_data_parent && !parent_bp.is_data {
            return Err(VantaError::new(
                format!(
                    "data blueprint `{name}` can only inherit from a data blueprint (`{}` is not data)",
                    parent.name
                ),
                1,
                1,
            ));
        }
        if parent.name == name {
            return Err(VantaError::new(
                format!("blueprint `{name}` cannot inherit from itself"),
                1,
                1,
            ));
        }
        let mut walk = Some(parent.name.as_str());
        let mut seen = HashSet::new();
        seen.insert(name.to_string());
        while let Some(cur) = walk {
            if !seen.insert(cur.to_string()) {
                return Err(VantaError::new(
                    format!("circular blueprint inheritance involving `{name}`"),
                    1,
                    1,
                ));
            }
            walk = self
                .blueprints
                .get(cur)
                .and_then(|bp| bp.parent.as_deref());
        }
        Ok((Some(parent.name.clone()), parent.inherit_private))
    }

    fn blueprint_chain_root_to_leaf(&self, name: &str) -> Result<Vec<String>> {
        let mut chain = Vec::new();
        let mut cur = Some(name.to_string());
        let mut seen = HashSet::new();
        while let Some(n) = cur {
            if !seen.insert(n.clone()) {
                return Err(VantaError::new(
                    format!("circular blueprint inheritance involving `{name}`"),
                    1,
                    1,
                ));
            }
            let parent = self.blueprints.get(&n).and_then(|bp| bp.parent.clone());
            chain.push(n);
            cur = parent;
        }
        chain.reverse();
        Ok(chain)
    }

    fn is_blueprint_subtype(&self, child: &str, parent: &str) -> bool {
        let mut cur = Some(child);
        let mut seen = HashSet::new();
        while let Some(name) = cur {
            if !seen.insert(name.to_string()) {
                return false;
            }
            if name == parent {
                return true;
            }
            cur = self
                .blueprints
                .get(name)
                .and_then(|bp| bp.parent.as_deref());
        }
        false
    }

    fn find_field_def(
        &self,
        start_blueprint: &str,
        field: &str,
    ) -> Option<(String, BlueprintFieldDef)> {
        let mut cur = Some(start_blueprint);
        let mut seen = HashSet::new();
        while let Some(name) = cur {
            if !seen.insert(name.to_string()) {
                return None;
            }
            let bp = self.blueprints.get(name)?;
            if let Some((_, def)) = bp.fields.iter().find(|(n, _)| n == field) {
                return Some((name.to_string(), def.clone()));
            }
            cur = bp.parent.as_deref();
        }
        None
    }

    fn find_method_def(
        &self,
        start_blueprint: &str,
        method: &str,
    ) -> Option<(String, BlueprintMethodDef)> {
        let mut cur = Some(start_blueprint);
        let mut seen = HashSet::new();
        while let Some(name) = cur {
            if !seen.insert(name.to_string()) {
                return None;
            }
            let bp = self.blueprints.get(name)?;
            if let Some(def) = bp.methods.get(method) {
                return Some((name.to_string(), def.clone()));
            }
            cur = bp.parent.as_deref();
        }
        None
    }

    /// Invoke a public blueprint magic method if present.
    /// Returns `None` when the receiver is not a blueprint or the method is missing/private.
    fn try_magic_method(
        &mut self,
        instance: &Value,
        method_name: &str,
        extra_args: Vec<Value>,
    ) -> Option<Result<(Value, Value)>> {
        let bp_name = match instance {
            Value::Object {
                blueprint_name: Some(name),
                ..
            } => name.clone(),
            _ => return None,
        };
        let (owner, method) = self.find_method_def(&bp_name, method_name)?;
        if method.visibility != Visibility::Public {
            return None;
        }
        let mut values = Vec::with_capacity(extra_args.len() + 1);
        values.push(instance.clone());
        values.extend(extra_args);
        let previous_bp = self.method_blueprint.replace(owner);
        let result = self.invoke_blueprint_method(&method.function, values);
        self.method_blueprint = previous_bp;
        Some(result)
    }

    fn stringify_value(&mut self, value: &Value) -> Result<String> {
        if let Some(result) = self.try_magic_method(value, "__str__", vec![]) {
            return match result? {
                (Value::String(s), _) => Ok(s),
                (other, _) => Err(VantaError::new(
                    format!(
                        "`__str__` must return `string`, got `{}`",
                        other.type_name()
                    ),
                    1,
                    1,
                )),
            };
        }
        if let Some(result) = self.try_magic_method(value, "__repr__", vec![]) {
            return match result? {
                (Value::String(s), _) => Ok(s),
                (other, _) => Err(VantaError::new(
                    format!(
                        "`__repr__` must return `string`, got `{}`",
                        other.type_name()
                    ),
                    1,
                    1,
                )),
            };
        }
        Ok(value.display())
    }

    fn eval_binary_op(
        &mut self,
        op: BinaryOp,
        left: &Value,
        right: &Value,
        left_expr: Option<&Expr>,
        right_expr: Option<&Expr>,
    ) -> Result<Value> {
        match op {
            BinaryOp::EqualEqual | BinaryOp::BangEqual => {
                let negate = matches!(op, BinaryOp::BangEqual);
                if let Some(result) = self.try_magic_method(left, "__eq__", vec![right.clone()]) {
                    let (ret, mutated) = result?;
                    if let Some(expr) = left_expr {
                        self.write_back_receiver(expr, mutated)?;
                    }
                    let eq = expect_magic_bool("__eq__", ret)?;
                    return Ok(Value::Bool(if negate { !eq } else { eq }));
                }
                if let Some(result) = self.try_magic_method(right, "__eq__", vec![left.clone()]) {
                    let (ret, mutated) = result?;
                    if let Some(expr) = right_expr {
                        self.write_back_receiver(expr, mutated)?;
                    }
                    let eq = expect_magic_bool("__eq__", ret)?;
                    return Ok(Value::Bool(if negate { !eq } else { eq }));
                }
                let eq = values_equal(left.peel_unknown(), right.peel_unknown());
                Ok(Value::Bool(if negate { !eq } else { eq }))
            }
            BinaryOp::Less => {
                if let Some(result) = self.try_magic_method(left, "__lt__", vec![right.clone()]) {
                    let (ret, mutated) = result?;
                    if let Some(expr) = left_expr {
                        self.write_back_receiver(expr, mutated)?;
                    }
                    return Ok(Value::Bool(expect_magic_bool("__lt__", ret)?));
                }
                eval_binary(op, left, right)
            }
            BinaryOp::Add => {
                if let Some(result) = self.try_magic_method(left, "__add__", vec![right.clone()]) {
                    let (ret, mutated) = result?;
                    if let Some(expr) = left_expr {
                        self.write_back_receiver(expr, mutated)?;
                    }
                    return Ok(ret);
                }
                left.reject_unknown()?;
                right.reject_unknown()?;
                match (left, right) {
                    (Value::Number(l), Value::Number(r)) => Ok(Value::Number(l + r)),
                    (Value::String(l), Value::String(r)) => {
                        Ok(Value::String(format!("{l}{r}")))
                    }
                    (Value::String(l), r) => {
                        let rs = self.stringify_value(r)?;
                        Ok(Value::String(format!("{l}{rs}")))
                    }
                    (l, Value::String(r)) => {
                        let ls = self.stringify_value(l)?;
                        Ok(Value::String(format!("{ls}{r}")))
                    }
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
                }
            }
            BinaryOp::In => {
                if let Value::Map { entries, .. } = right {
                    let key = value_to_map_key(left)?;
                    return Ok(Value::Bool(entries.contains_key(&key)));
                }
                if let Some(result) =
                    self.try_magic_method(right, "__contains__", vec![left.clone()])
                {
                    let (ret, mutated) = result?;
                    if let Some(expr) = right_expr {
                        self.write_back_receiver(expr, mutated)?;
                    }
                    return Ok(Value::Bool(expect_magic_bool("__contains__", ret)?));
                }
                Err(VantaError::new(
                    format!(
                        "operator `in` requires a map or a blueprint with `__contains__` on the right, got `{}`",
                        right.type_name()
                    ),
                    1,
                    1,
                ))
            }
            _ => eval_binary(op, left, right),
        }
    }

    fn builtin_len_value(&mut self, values: &[Value]) -> Result<Value> {
        expect_arity("len", values, 1, 1)?;
        if let Some(result) = self.try_magic_method(&values[0], "__len__", vec![]) {
            return match result? {
                (Value::Number(n), _) => Ok(Value::Number(n)),
                (other, _) => Err(VantaError::new(
                    format!("`__len__` must return `int`, got `{}`", other.type_name()),
                    1,
                    1,
                )),
            };
        }
        builtin_len(values)
    }

    fn builtin_str_value(&mut self, values: &[Value]) -> Result<Value> {
        expect_arity("str", values, 1, 1)?;
        Ok(Value::String(self.stringify_value(&values[0])?))
    }

    /// `expr like Type` — convert primitives, otherwise coerce/validate.
    fn convert_like(&mut self, value: Value, ty: &TypeExpr) -> Result<Value> {
        let expected = self.resolve_type(ty)?;
        match &expected {
            TypeExpr::Named(name) if name == "string" => {
                Ok(Value::String(self.stringify_value(&value)?))
            }
            TypeExpr::Named(name) if name == "int" => convert_to_int(value),
            TypeExpr::Named(name) if name == "float" => convert_to_float(value),
            TypeExpr::Named(name) if name == "bool" => convert_to_bool(value),
            _ => self.coerce_to_type("<like>", &expected, value),
        }
    }

    fn construct_blueprint(&mut self, name: &str, args: Vec<Value>) -> Result<Value> {
        let chain = self.blueprint_chain_root_to_leaf(name)?;
        let mut fields = HashMap::new();
        for bp_name in &chain {
            let blueprint = self.blueprints.get(bp_name).cloned().ok_or_else(|| {
                VantaError::new(format!("undefined blueprint `{bp_name}`"), 1, 1)
            })?;
            for (field_name, field_def) in &blueprint.fields {
                let mut value = self.eval_expr(&field_def.initializer)?;
                // Data fields start as `null` until the constructor assigns; skip coerce for null.
                if let Some(ty) = &field_def.type_annotation {
                    if !matches!(value, Value::Null) {
                        value = self.coerce_to_type(field_name, ty, value)?;
                    }
                }
                fields.insert(field_name.clone(), value);
            }
        }

        let instance = Value::Object {
            fields,
            interface_name: None,
            blueprint_name: Some(name.to_string()),
        };

        let constructor = self
            .blueprints
            .get(name)
            .and_then(|bp| bp.methods.get("constructor").cloned())
            .ok_or_else(|| {
                VantaError::new(
                    format!("blueprint `{name}` has no `constructor`"),
                    1,
                    1,
                )
            })?;

        let mut call_args = Vec::with_capacity(args.len() + 1);
        call_args.push(instance);
        call_args.extend(args);

        let previous_bp = self.method_blueprint.replace(name.to_string());
        let result = self.invoke_blueprint_method(&constructor.function, call_args);
        self.method_blueprint = previous_bp;
        let (_returned, instance) = result?;
        Ok(instance)
    }

    /// Runs a blueprint method. `values` must already include `this` as the first argument.
    /// Returns `(return_value, mutated_this)`.
    fn invoke_blueprint_method(
        &mut self,
        function: &FunctionObject,
        values: Vec<Value>,
    ) -> Result<(Value, Value)> {
        let previous_locals = std::mem::take(&mut self.locals);
        self.locals = function.captured.clone();
        self.bind_arguments(&function.name, &function.params, values)?;

        // `this` must be mutable so methods can assign to `this.field`.
        if let Some(cell) = self.locals.get("this") {
            cell.borrow_mut().mutable = true;
        }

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
            let this_value = self
                .locals
                .get("this")
                .map(|cell| cell.borrow().value.clone())
                .ok_or_else(|| VantaError::new("missing `this` in blueprint method", 1, 1))?;

            let returned = if let Some(expected) = &function.return_type {
                let got = returned.type_name();
                match self.coerce_to_type("return", expected, returned) {
                    Ok(v) => v,
                    Err(_) => {
                        return Err(VantaError::new(
                            format!(
                                "return type mismatch for `{}`: expected `{}`, got `{got}`",
                                function.name,
                                format_type(expected),
                            ),
                            1,
                            1,
                        ));
                    }
                }
            } else {
                returned
            };
            Ok((returned, this_value))
        })();
        self.function_depth -= 1;
        self.locals = previous_locals;
        result
    }

    fn can_access_member(&self, owner_blueprint: &str, visibility: Visibility) -> bool {
        match visibility {
            Visibility::Public => true,
            Visibility::Private => {
                let Some(current) = self.method_blueprint.as_deref() else {
                    return false;
                };
                if current == owner_blueprint {
                    return true;
                }
                // Immediate child declared as `Parent:*` may access Parent's privates.
                if let Some(bp) = self.blueprints.get(current) {
                    if bp.parent.as_deref() == Some(owner_blueprint) && bp.inherit_private {
                        return true;
                    }
                }
                false
            }
        }
    }

    fn coerce_to_type(&self, name: &str, expected: &TypeExpr, value: Value) -> Result<Value> {
        let expected = self.resolve_type(expected)?;
        self.coerce_to_resolved_type(name, &expected, value)
    }

    fn coerce_to_resolved_type(
        &self,
        name: &str,
        expected: &TypeExpr,
        value: Value,
    ) -> Result<Value> {
        // TS-like: unknown values may only flow into `unknown` or `any`.
        if matches!(&value, Value::Unknown(_)) {
            return match expected {
                TypeExpr::Named(type_name) if type_name == "unknown" => Ok(value),
                TypeExpr::Named(type_name) if type_name == "any" => Ok(value.unwrap_unknown()),
                TypeExpr::Union(parts) => {
                    let mut last_err = None;
                    for part in parts {
                        match self.coerce_to_resolved_type(name, part, value.clone()) {
                            Ok(v) => return Ok(v),
                            Err(err) => last_err = Some(err),
                        }
                    }
                    Err(last_err.unwrap_or_else(|| {
                        VantaError::new(
                            format!(
                                "type mismatch for `{name}`: expected `{}`, got `unknown`",
                                format_type(expected)
                            ),
                            1,
                            1,
                        )
                    }))
                }
                _ => Err(VantaError::new(
                    format!(
                        "type mismatch for `{name}`: expected `{}`, got `unknown`",
                        format_type(expected)
                    ),
                    1,
                    1,
                )),
            };
        }

        match expected {
            TypeExpr::Named(type_name) if type_name == "any" => Ok(value.unwrap_unknown()),
            TypeExpr::Named(type_name) if type_name == "unknown" => Ok(value.wrap_unknown()),
            TypeExpr::Named(type_name) if self.interfaces.contains_key(type_name) => {
                self.tag_object_as_interface(name, type_name, value)
            }
            TypeExpr::Named(type_name) if self.blueprints.contains_key(type_name) => {
                match &value {
                    Value::Object {
                        blueprint_name: Some(bp),
                        ..
                    } if self.is_blueprint_subtype(bp, type_name) => Ok(value),
                    other => Err(VantaError::new(
                        format!(
                            "type mismatch for `{name}`: expected `{type_name}`, got `{}`",
                            other.type_name()
                        ),
                        1,
                        1,
                    )),
                }
            }
            TypeExpr::Named(type_name) if self.enums.contains_key(type_name) => {
                if self.value_is_enum_member(type_name, &value) {
                    Ok(value)
                } else {
                    Err(VantaError::new(
                        format!(
                            "type mismatch for `{name}`: expected `{type_name}`, got `{}`",
                            value.type_name()
                        ),
                        1,
                        1,
                    ))
                }
            }
            TypeExpr::Union(parts) => {
                let mut last_err = None;
                for part in parts {
                    match self.coerce_to_resolved_type(name, part, value.clone()) {
                        Ok(v) => return Ok(v),
                        Err(err) => last_err = Some(err),
                    }
                }
                Err(last_err.unwrap_or_else(|| {
                    VantaError::new(
                        format!(
                            "type mismatch for `{name}`: expected `{}`, got `{}`",
                            format_type(expected),
                            value.type_name()
                        ),
                        1,
                        1,
                    )
                }))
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
            TypeExpr::Map {
                key: key_ty,
                value: value_ty,
            } => match value {
                Value::Map { entries, .. } => {
                    let expected_kind = map_key_kind_from_type(key_ty)?;
                    let mut out = HashMap::new();
                    for (key, entry_value) in entries {
                        let actual_kind = map_key_kind(&key);
                        if actual_kind != expected_kind {
                            return Err(VantaError::new(
                                format!(
                                    "type mismatch for `{name}`: expected map key `{}`, got `{}`",
                                    map_key_kind_name(expected_kind),
                                    map_key_kind_name(actual_kind)
                                ),
                                1,
                                1,
                            ));
                        }
                        let coerced = self.coerce_to_type(
                            &format!("{name}[{}]", map_key_to_value(&key).display()),
                            value_ty,
                            entry_value,
                        )?;
                        out.insert(key, coerced);
                    }
                    Ok(Value::Map {
                        entries: out,
                        key_kind: Some(expected_kind),
                    })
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
                if !is_builtin_type_name(type_name)
                    && !self.interfaces.contains_key(type_name)
                    && !self.blueprints.contains_key(type_name)
                    && !self.enums.contains_key(type_name) =>
            {
                Err(VantaError::new(
                    format!("unknown type `{type_name}`"),
                    1,
                    1,
                ))
            }
            _ => {
                if self.type_matches_resolved(expected, &value) {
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
            blueprint_name: None,
        })
    }

    fn type_matches(&self, expected: &TypeExpr, value: &Value) -> bool {
        match self.resolve_type(expected) {
            Ok(resolved) => self.type_matches_resolved(&resolved, value),
            Err(_) => false,
        }
    }

    fn type_matches_resolved(&self, expected: &TypeExpr, value: &Value) -> bool {
        if matches!(value, Value::Unknown(_)) {
            return matches!(
                expected,
                TypeExpr::Named(name) if name == "any" || name == "unknown"
            ) || matches!(expected, TypeExpr::Union(parts) if parts
                .iter()
                .any(|part| self.type_matches_resolved(part, value)));
        }

        match (expected, value) {
            (TypeExpr::Named(name), _) if name == "any" || name == "unknown" => true,
            (TypeExpr::Named(name), Value::String(_)) if name == "string" => true,
            (TypeExpr::Named(name), Value::Number(_)) if name == "int" || name == "number" => true,
            (TypeExpr::Named(name), Value::Float(_)) if name == "float" || name == "number" => true,
            (TypeExpr::Named(name), Value::Bool(_)) if name == "bool" => true,
            (TypeExpr::Named(name), Value::Null) if name == "null" || name == "void" => true,
            (TypeExpr::Named(name), Value::Function(_)) if name == "function" => true,
            (TypeExpr::Named(name), value) if self.interfaces.contains_key(name) => {
                self.object_matches_interface(name, value).is_ok()
            }
            (
                TypeExpr::Named(name),
                Value::Object {
                    blueprint_name: Some(bp),
                    ..
                },
            ) if self.blueprints.contains_key(name) => self.is_blueprint_subtype(bp, name),
            (TypeExpr::Named(name), value) if self.enums.contains_key(name) => {
                self.value_is_enum_member(name, value)
            }
            (TypeExpr::Union(parts), value) => parts
                .iter()
                .any(|part| self.type_matches_resolved(part, value)),
            (TypeExpr::Named(_), _) => false,
            (TypeExpr::Array(inner), Value::Array(items)) => {
                items.iter().all(|item| self.type_matches(inner, item))
            }
            (
                TypeExpr::Map {
                    key: key_ty,
                    value: value_ty,
                },
                Value::Map { entries, key_kind },
            ) => match map_key_kind_from_type(key_ty) {
                Ok(expected_kind) => {
                    let kind_ok = match key_kind {
                        None => entries.is_empty(),
                        Some(kind) => *kind == expected_kind,
                    };
                    kind_ok
                        && entries
                            .iter()
                            .all(|(k, v)| map_key_kind(k) == expected_kind && self.type_matches(value_ty, v))
                }
                Err(_) => false,
            },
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

    fn value_is_enum_member(&self, enum_name: &str, value: &Value) -> bool {
        let Some(def) = self.enums.get(enum_name) else {
            return false;
        };
        def.variants
            .values()
            .any(|variant| values_equal(variant, value))
    }

    fn declare(&mut self, name: String, value: Value, mutable: bool) -> Result<()> {
        self.declare_with_type(name, value, mutable, None, false)
    }

    fn declare_with_type(
        &mut self,
        name: String,
        value: Value,
        mutable: bool,
        declared_type: Option<TypeExpr>,
        global: bool,
    ) -> Result<()> {
        let force_global = global || self.function_depth == 0;
        let existing_mutable = if force_global {
            self.globals.get(&name).map(|b| b.mutable)
        } else {
            self.locals.get(&name).map(|cell| cell.borrow().mutable)
        };
        if let Some(false) = existing_mutable {
            return Err(VantaError::new(
                format!("cannot redeclare const `{name}`"),
                1,
                1,
            ));
        }

        let binding = Binding {
            value,
            mutable,
            declared_type,
        };
        if force_global {
            self.globals.insert(name, binding);
        } else {
            self.locals
                .insert(name, Rc::new(RefCell::new(binding)));
        }
        Ok(())
    }

    fn assign_global(&mut self, name: &str, value: Value) -> Result<()> {
        let Some(binding) = self.globals.get(name) else {
            return Err(VantaError::new(
                format!("undefined variable `{name}`"),
                1,
                1,
            ));
        };
        if !binding.mutable {
            return Err(VantaError::new(
                format!("cannot assign to const `{name}`"),
                1,
                1,
            ));
        }
        let declared_type = binding.declared_type.clone();
        let value = if let Some(expected) = &declared_type {
            self.coerce_to_type(name, expected, value)?
        } else {
            value
        };
        if let Some(binding) = self.globals.get_mut(name) {
            binding.value = value;
            return Ok(());
        }
        Err(VantaError::new(
            format!("undefined variable `{name}`"),
            1,
            1,
        ))
    }

    fn assign(&mut self, name: &str, value: Value) -> Result<()> {
        let declared_type = if self.function_depth > 0 {
            if let Some(cell) = self.locals.get(name) {
                let b = cell.borrow();
                Some((b.mutable, b.declared_type.clone()))
            } else {
                self.globals
                    .get(name)
                    .map(|b| (b.mutable, b.declared_type.clone()))
            }
        } else {
            self.globals
                .get(name)
                .map(|b| (b.mutable, b.declared_type.clone()))
        };

        let Some((mutable, declared_type)) = declared_type else {
            return Err(VantaError::new(
                format!("undefined variable `{name}`"),
                1,
                1,
            ));
        };
        if !mutable {
            return Err(VantaError::new(
                format!("cannot assign to const `{name}`"),
                1,
                1,
            ));
        }

        let value = if let Some(expected) = &declared_type {
            self.coerce_to_type(name, expected, value)?
        } else {
            value
        };

        if self.function_depth > 0 {
            if let Some(cell) = self.locals.get(name) {
                cell.borrow_mut().value = value;
                return Ok(());
            }
        }
        if let Some(binding) = self.globals.get_mut(name) {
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
                .ok_or_else(|| VantaError::new(format!("undefined variable `{name}`"), 1, 1)),
            AssignTarget::Member { object, field } => self.eval_member(object, field),
            AssignTarget::Index { object, index } => {
                let object_val = self.eval_expr(object)?;
                let index_val = self.eval_expr(index)?;
                index_value(&object_val, &index_val)
            }
        }
    }

    fn assign_to_target(&mut self, target: &AssignTarget, value: Value) -> Result<()> {
        match target {
            AssignTarget::Name(name) => self.assign(name, value),
            AssignTarget::Member { object, field } => {
                let (root, path) = member_assign_path(object, field)?;
                self.assign_member_path(&root, &path, value)
            }
            AssignTarget::Index { object, index } => {
                let index_val = self.eval_expr(index)?;
                self.assign_index_path(object, &index_val, value)
            }
        }
    }

    fn assign_index_path(
        &mut self,
        object: &Expr,
        index: &Value,
        value: Value,
    ) -> Result<()> {
        let (root, path) = lvalue_path(object)?;
        let mutable = self.with_binding_mut(&root, |b| b.mutable).ok_or_else(|| {
            VantaError::new(format!("undefined variable `{root}`"), 1, 1)
        })?;
        if !mutable {
            return Err(VantaError::new(
                format!("cannot assign to const `{root}`"),
                1,
                1,
            ));
        }

        enum Step {
            Field(String),
            Index(Value),
        }
        let mut steps: Vec<Step> = Vec::new();
        for seg in &path {
            match seg {
                LValueSeg::Field(name) => steps.push(Step::Field(name.clone())),
                LValueSeg::Index(expr) => steps.push(Step::Index(self.eval_expr(expr)?)),
            }
        }
        steps.push(Step::Index(index.clone()));

        let declared = self
            .with_binding_mut(&root, |b| b.declared_type.clone())
            .flatten();

        // Coerce when assigning into a top-level typed map: `var m: map[K,V]; m[k] = v`
        let mut value = value;
        if path.is_empty() {
            if let Some(ty) = &declared {
                if let Ok(TypeExpr::Map {
                    key: key_ty,
                    value: value_ty,
                }) = self.resolve_type(ty)
                {
                    let key = value_to_map_key(index)?;
                    let kind = map_key_kind(&key);
                    let expected_kind = map_key_kind_from_type(&key_ty)?;
                    if kind != expected_kind {
                        return Err(VantaError::new(
                            format!(
                                "map key type mismatch: expected `{}`, got `{}`",
                                map_key_kind_name(expected_kind),
                                map_key_kind_name(kind)
                            ),
                            1,
                            1,
                        ));
                    }
                    value = self.coerce_to_type(
                        &format!("{root}[{}]", index.display()),
                        &value_ty,
                        value,
                    )?;
                }
            }
        }

        self.with_binding_mut(&root, |binding| {
            let mut current = &mut binding.value;
            let last = steps.len() - 1;
            for (i, step) in steps.iter().enumerate() {
                if i == last {
                    return match (current, step) {
                        (Value::Map { entries, key_kind }, Step::Index(idx)) => {
                            let key = value_to_map_key(idx)?;
                            let kind = map_key_kind(&key);
                            match key_kind {
                                None => *key_kind = Some(kind),
                                Some(existing) if *existing == kind => {}
                                Some(existing) => {
                                    return Err(VantaError::new(
                                        format!(
                                            "map key type mismatch: expected `{}`, got `{}`",
                                            map_key_kind_name(*existing),
                                            map_key_kind_name(kind)
                                        ),
                                        1,
                                        1,
                                    ));
                                }
                            }
                            entries.insert(key, value);
                            Ok(())
                        }
                        (Value::Array(items), Step::Index(idx)) => {
                            let Value::Number(n) = idx else {
                                return Err(VantaError::new(
                                    format!("index must be `int`, got `{}`", idx.type_name()),
                                    1,
                                    1,
                                ));
                            };
                            if *n < 0 {
                                return Err(VantaError::new("index out of bounds", 1, 1));
                            }
                            let idx_usize = *n as usize;
                            if idx_usize >= items.len() {
                                return Err(VantaError::new(
                                    format!(
                                        "index {n} out of bounds for length {}",
                                        items.len()
                                    ),
                                    1,
                                    1,
                                ));
                            }
                            items[idx_usize] = value;
                            Ok(())
                        }
                        (other, _) => Err(VantaError::new(
                            format!("cannot index-assign into `{}`", other.type_name()),
                            1,
                            1,
                        )),
                    };
                }
                current = match step {
                    Step::Field(field) => match current {
                        Value::Object { fields, .. } => fields.get_mut(field).ok_or_else(|| {
                            VantaError::new(format!("object has no field `{field}`"), 1, 1)
                        })?,
                        other => {
                            return Err(VantaError::new(
                                format!("cannot set field on `{}`", other.type_name()),
                                1,
                                1,
                            ));
                        }
                    },
                    Step::Index(idx) => match current {
                        Value::Map { entries, .. } => {
                            let key = value_to_map_key(idx)?;
                            entries.get_mut(&key).ok_or_else(|| {
                                VantaError::new(
                                    format!("map has no key `{}`", idx.display()),
                                    1,
                                    1,
                                )
                            })?
                        }
                        Value::Array(items) => {
                            let Value::Number(n) = idx else {
                                return Err(VantaError::new(
                                    format!("index must be `int`, got `{}`", idx.type_name()),
                                    1,
                                    1,
                                ));
                            };
                            if *n < 0 {
                                return Err(VantaError::new("index out of bounds", 1, 1));
                            }
                            let idx_usize = *n as usize;
                            let len = items.len();
                            items.get_mut(idx_usize).ok_or_else(|| {
                                VantaError::new(
                                    format!("index {n} out of bounds for length {len}"),
                                    1,
                                    1,
                                )
                            })?
                        }
                        other => {
                            return Err(VantaError::new(
                                format!("cannot index into `{}`", other.type_name()),
                                1,
                                1,
                            ));
                        }
                    },
                };
            }
            Err(VantaError::new("invalid index assignment path", 1, 1))
        })
        .unwrap_or_else(|| {
            Err(VantaError::new(
                format!("undefined variable `{root}`"),
                1,
                1,
            ))
        })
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

        let mutable = self.with_binding_mut(root, |b| b.mutable).ok_or_else(|| {
            VantaError::new(format!("undefined variable `{root}`"), 1, 1)
        })?;
        if !mutable {
            return Err(VantaError::new(
                format!("cannot assign to const `{root}`"),
                1,
                1,
            ));
        }

        let field = path.last().unwrap();
        let parent_path = &path[..path.len() - 1];

        let (interface_name, blueprint_name, declared_ty, field_optional) = {
            let root_val = self.lookup(root).ok_or_else(|| {
                VantaError::new(format!("undefined variable `{root}`"), 1, 1)
            })?;
            let mut current = &root_val;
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
                Value::Object {
                    interface_name,
                    blueprint_name,
                    ..
                } => {
                    let iface_name = interface_name.clone();
                    let bp_name = blueprint_name.clone();
                    let (declared_ty, field_optional) = if let Some(name) = &bp_name {
                        match self.find_field_def(name, field) {
                            Some((_, def)) => (def.type_annotation, def.optional),
                            None => (None, false),
                        }
                    } else {
                        let declared_ty = iface_name.as_ref().and_then(|name| {
                            self.interfaces.get(name).and_then(|iface| {
                                iface
                                    .fields
                                    .iter()
                                    .find(|(n, _)| n == field)
                                    .map(|(_, ty)| ty.clone())
                            })
                        });
                        (declared_ty, false)
                    };
                    (iface_name, bp_name, declared_ty, field_optional)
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

        if let Some(bp_name) = &blueprint_name {
            self.ensure_blueprint_field_writable(bp_name, field)?;
        } else {
            self.ensure_field_writable(interface_name.as_deref(), field)?;
        }
        let value = if let Some(ty) = declared_ty {
            if field_optional && matches!(value, Value::Null) {
                value
            } else {
                self.coerce_to_type(field, &ty, value)?
            }
        } else {
            value
        };

        self.with_binding_mut(root, |binding| {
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
        })
        .unwrap_or_else(|| {
            Err(VantaError::new(
                format!("undefined variable `{root}`"),
                1,
                1,
            ))
        })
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

    fn ensure_blueprint_field_writable(&self, blueprint_name: &str, field: &str) -> Result<()> {
        let Some((owner, field_def)) = self.find_field_def(blueprint_name, field) else {
            return Err(VantaError::new(
                format!(
                    "cannot set unknown field `{field}` on blueprint `{blueprint_name}`"
                ),
                1,
                1,
            ));
        };
        if !self.can_access_member(&owner, field_def.visibility) {
            return Err(VantaError::new(
                format!("field `{field}` is private"),
                1,
                1,
            ));
        }
        Ok(())
    }

    fn write_back_receiver(&mut self, receiver: &Expr, value: Value) -> Result<()> {
        match receiver {
            Expr::Identifier(name) => {
                if self.binding_exists(name) {
                    self.assign(name, value)
                } else {
                    // Ephemeral receiver (e.g. `Counter(1).inc()`); drop mutations.
                    Ok(())
                }
            }
            Expr::Member { object, field } => {
                let (root, path) = member_assign_path(object, field)?;
                if self.binding_exists(&root) {
                    self.assign_member_path(&root, &path, value)
                } else {
                    Ok(())
                }
            }
            _ => Ok(()),
        }
    }

    fn binding_exists(&self, name: &str) -> bool {
        if self.function_depth > 0 && self.locals.contains_key(name) {
            return true;
        }
        self.globals.contains_key(name)
    }

    fn with_binding_mut<R>(&mut self, name: &str, f: impl FnOnce(&mut Binding) -> R) -> Option<R> {
        if self.function_depth > 0 {
            if let Some(cell) = self.locals.get(name).cloned() {
                return Some(f(&mut cell.borrow_mut()));
            }
        }
        self.globals.get_mut(name).map(f)
    }

    fn lookup(&self, name: &str) -> Option<Value> {
        if let Some(cell) = self.locals.get(name) {
            return Some(cell.borrow().value.clone());
        }
        self.globals.get(name).map(|b| b.value.clone())
    }

    #[cfg(test)]
    pub(crate) fn test_global(&self, name: &str) -> Option<Value> {
        self.globals.get(name).map(|b| b.value.clone())
    }

    fn eval_expr(&mut self, expr: &Expr) -> Result<Value> {
        match expr {
            Expr::String(s) => Ok(Value::String(s.clone())),
            Expr::Interpolated(parts) => {
                let mut out = String::new();
                for part in parts {
                    match part {
                        InterpPart::Text(text) => out.push_str(text),
                        InterpPart::Expr(inner) => {
                            let value = self.eval_expr(inner)?;
                            out.push_str(&self.stringify_value(&value)?);
                        }
                    }
                }
                Ok(Value::String(out))
            }
            Expr::Number(n) => Ok(Value::Number(*n)),
            Expr::Float(n) => Ok(Value::Float(*n)),
            Expr::Bool(b) => Ok(Value::Bool(*b)),
            Expr::Null => Ok(Value::Null),
            Expr::UnaryNeg(inner) => {
                let value = self.eval_expr(inner)?;
                value.reject_unknown()?;
                match value {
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
                }
            }
            Expr::UnaryNot(inner) => {
                let value = self.eval_expr(inner)?;
                Ok(Value::Bool(!value.as_bool()?))
            }
            Expr::Like { value, ty } => {
                let value = self.eval_expr(value)?;
                self.convert_like(value, ty)
            }
            Expr::Identifier(name) => {
                if let Some(value) = self.lookup(name) {
                    return Ok(value);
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
                let mut values = Vec::new();
                for element in elements {
                    match element {
                        ArrayElem::Expr(expr) => values.push(self.eval_expr(expr)?),
                        ArrayElem::Spread(expr) => {
                            let spread = self.eval_expr(expr)?;
                            spread.reject_unknown()?;
                            match spread {
                                Value::Array(items) | Value::Tuple(items) => {
                                    values.extend(items);
                                }
                                other => {
                                    return Err(VantaError::new(
                                        format!(
                                            "cannot spread `{}` in array literal",
                                            other.type_name()
                                        ),
                                        1,
                                        1,
                                    ));
                                }
                            }
                        }
                    }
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
                for field in fields {
                    match field {
                        ObjectField::Field(key, value_expr) => {
                            map.insert(key.clone(), self.eval_expr(value_expr)?);
                        }
                        ObjectField::Spread(expr) => {
                            let spread = self.eval_expr(expr)?;
                            spread.reject_unknown()?;
                            match spread {
                                Value::Object { fields, .. } => {
                                    for (key, value) in fields {
                                        map.insert(key, value);
                                    }
                                }
                                other => {
                                    return Err(VantaError::new(
                                        format!(
                                            "cannot spread `{}` in object literal",
                                            other.type_name()
                                        ),
                                        1,
                                        1,
                                    ));
                                }
                            }
                        }
                    }
                }
                Ok(Value::Object {
                    fields: map,
                    interface_name: None,
                    blueprint_name: None,
                })
            }
            Expr::Map { entries } => {
                let mut map = HashMap::new();
                let mut key_kind: Option<MapKeyKind> = None;
                for (key_expr, value_expr) in entries {
                    let key_val = self.eval_expr(key_expr)?;
                    let key = value_to_map_key(&key_val)?;
                    let kind = map_key_kind(&key);
                    match key_kind {
                        None => key_kind = Some(kind),
                        Some(existing) if existing == kind => {}
                        Some(existing) => {
                            return Err(VantaError::new(
                                format!(
                                    "map key type mismatch: expected `{}`, got `{}`",
                                    map_key_kind_name(existing),
                                    map_key_kind_name(kind)
                                ),
                                1,
                                1,
                            ));
                        }
                    }
                    if map.contains_key(&key) {
                        return Err(VantaError::new(
                            format!("duplicate map key `{}`", key_val.display()),
                            1,
                            1,
                        ));
                    }
                    map.insert(key, self.eval_expr(value_expr)?);
                }
                Ok(Value::Map {
                    entries: map,
                    key_kind,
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
                BinaryOp::NullCoalesce => {
                    let left_val = self.eval_expr(left)?;
                    if !matches!(left_val.peel_unknown(), Value::Null) {
                        return Ok(left_val);
                    }
                    self.eval_expr(right)
                }
                _ => {
                    let left_val = self.eval_expr(left)?;
                    let right_val = self.eval_expr(right)?;
                    self.eval_binary_op(*op, &left_val, &right_val, Some(left), Some(right))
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
            Expr::Lambda {
                params,
                return_type,
                body,
                is_async,
            } => {
                let (captured, captured_method_blueprint) = if self.function_depth > 0 {
                    (self.locals.clone(), self.method_blueprint.clone())
                } else {
                    (HashMap::new(), None)
                };
                Ok(Value::Function(Rc::new(FunctionObject {
                    name: "<lambda>".to_string(),
                    params: params.clone(),
                    return_type: return_type.clone(),
                    body: body.clone(),
                    is_async: *is_async,
                    captured,
                    captured_method_blueprint,
                })))
            }
            Expr::Await(inner) => {
                let value = self.eval_expr(inner)?;
                self.await_value(value)
            }
            Expr::SuperCall { method, args } => self.eval_super_call(method.as_deref(), args),
        }
    }

    fn await_value(&mut self, value: Value) -> Result<Value> {
        let Value::Promise(cell) = value else {
            return Ok(value);
        };
        // Cooperative wait: poll I/O, pump GUI, and let `rest.listen` accept more work.
        loop {
            if let Some(settled) = Self::try_settle_promise_cell(&cell) {
                return match settled {
                    Ok(value) => Ok(value),
                    Err(msg) => Err(VantaError::new(msg, 1, 1)),
                };
            }
            crate::stdlib_gui::pump_all_windows();
            crate::stdlib_rest::await_tick(self)?;
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Returns `None` while still pending; otherwise settles the cell to `Ready`.
    pub(crate) fn try_settle_promise_cell(
        cell: &Rc<RefCell<PromiseState>>,
    ) -> Option<std::result::Result<Value, String>> {
        let state = std::mem::replace(
            &mut *cell.borrow_mut(),
            PromiseState::Ready(Ok(Value::Null)),
        );
        match state {
            PromiseState::Ready(result) => {
                let out = result.clone();
                *cell.borrow_mut() = PromiseState::Ready(result);
                Some(out)
            }
            PromiseState::Pending(rx) => match rx.try_recv() {
                Ok(Ok(raw)) => {
                    let value = Value::promise_raw_to_value(raw);
                    *cell.borrow_mut() = PromiseState::Ready(Ok(value.clone()));
                    Some(Ok(value))
                }
                Ok(Err(msg)) => {
                    *cell.borrow_mut() = PromiseState::Ready(Err(msg.clone()));
                    Some(Err(msg))
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    *cell.borrow_mut() = PromiseState::Pending(rx);
                    None
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    let msg = "promise channel closed".to_string();
                    *cell.borrow_mut() = PromiseState::Ready(Err(msg.clone()));
                    Some(Err(msg))
                }
            },
        }
    }

    /// If `value` is a promise, try to settle it. `None` means still pending.
    #[allow(dead_code)]
    pub(crate) fn try_settle_promise(
        &mut self,
        value: &Value,
    ) -> Option<std::result::Result<Value, String>> {
        match value {
            Value::Promise(cell) => Self::try_settle_promise_cell(cell),
            other => Some(Ok(other.clone())),
        }
    }

    fn builtin_all(&mut self, values: &[Value]) -> Result<Value> {
        expect_arity("all", values, 1, 1)?;
        let Value::Array(items) = &values[0] else {
            return Err(VantaError::new(
                "`all` expected an array of promises",
                1,
                1,
            ));
        };
        let mut out = Vec::with_capacity(items.len());
        for item in items {
            out.push(self.await_value(item.clone())?);
        }
        Ok(Value::Array(out))
    }

    fn builtin_race(&mut self, values: &[Value]) -> Result<Value> {
        expect_arity("race", values, 1, 1)?;
        let Value::Array(items) = &values[0] else {
            return Err(VantaError::new(
                "`race` expected an array of promises",
                1,
                1,
            ));
        };
        if items.is_empty() {
            return Err(VantaError::new("`race` expected a non-empty array", 1, 1));
        }

        // Prefer already-ready promises; otherwise poll with try_recv in a loop.
        let mut cells: Vec<Option<Rc<RefCell<PromiseState>>>> = items
            .iter()
            .map(|item| match item {
                Value::Promise(cell) => Some(Rc::clone(cell)),
                _ => None,
            })
            .collect();

        for (i, item) in items.iter().enumerate() {
            if !matches!(item, Value::Promise(_)) {
                return Ok(item.clone());
            }
            if let Some(cell) = &cells[i] {
                let borrow = cell.borrow();
                if let PromiseState::Ready(result) = &*borrow {
                    return match result {
                        Ok(v) => Ok(v.clone()),
                        Err(msg) => Err(VantaError::new(msg.clone(), 1, 1)),
                    };
                }
            }
        }

        loop {
            for cell_opt in cells.iter_mut() {
                let Some(cell) = cell_opt else {
                    continue;
                };
                let mut state = cell.borrow_mut();
                match &mut *state {
                    PromiseState::Ready(result) => {
                        return match result {
                            Ok(v) => Ok(v.clone()),
                            Err(msg) => Err(VantaError::new(msg.clone(), 1, 1)),
                        };
                    }
                    PromiseState::Pending(rx) => match rx.try_recv() {
                        Ok(Ok(raw)) => {
                            let value = Value::promise_raw_to_value(raw);
                            *state = PromiseState::Ready(Ok(value.clone()));
                            return Ok(value);
                        }
                        Ok(Err(msg)) => {
                            *state = PromiseState::Ready(Err(msg.clone()));
                            return Err(VantaError::new(msg, 1, 1));
                        }
                        Err(std::sync::mpsc::TryRecvError::Empty) => {}
                        Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                            let msg = "promise channel closed".to_string();
                            *state = PromiseState::Ready(Err(msg.clone()));
                            return Err(VantaError::new(msg, 1, 1));
                        }
                    },
                }
            }
            crate::stdlib_gui::pump_all_windows();
            crate::stdlib_rest::await_tick(self)?;
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    fn eval_super_call(&mut self, method: Option<&str>, args: &[Expr]) -> Result<Value> {
        let current = self.method_blueprint.clone().ok_or_else(|| {
            VantaError::new("`super` is only valid inside a blueprint method", 1, 1)
        })?;
        let parent_name = self
            .blueprints
            .get(&current)
            .and_then(|bp| bp.parent.clone())
            .ok_or_else(|| {
                VantaError::new(
                    format!("blueprint `{current}` has no parent for `super`"),
                    1,
                    1,
                )
            })?;

        let method_name = method.unwrap_or("constructor");
        let (owner, method_def) = self
            .find_method_def(&parent_name, method_name)
            .ok_or_else(|| {
                VantaError::new(
                    format!("parent blueprint has no method `{method_name}`"),
                    1,
                    1,
                )
            })?;

        if method_name != "constructor"
            && !self.can_access_member(&owner, method_def.visibility)
        {
            return Err(VantaError::new(
                format!("method `{method_name}` is private"),
                1,
                1,
            ));
        }

        let mut values = Vec::with_capacity(args.len());
        for arg in args {
            values.push(self.eval_expr(arg)?);
        }

        let previous_bp = self.method_blueprint.replace(owner);
        let invoke_result = self.invoke_blueprint_method(&method_def.function, values);
        self.method_blueprint = previous_bp;
        let (returned, mutated_this) = invoke_result?;

        if let Some(cell) = self.locals.get("this") {
            cell.borrow_mut().value = mutated_this;
        }

        Ok(returned)
    }

    fn eval_member(&mut self, object: &Expr, field: &str) -> Result<Value> {
        let object_val = self.eval_expr(object)?;
        object_val.reject_unknown()?;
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
                    || matches!(module.native, Some(NativeModule::Game))
                        && crate::stdlib_game::is_game_function(field)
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
                    || matches!(module.native, Some(NativeModule::Os))
                        && crate::stdlib_os::is_os_function(field)
                    || matches!(module.native, Some(NativeModule::Path))
                        && crate::stdlib_path::is_path_function(field)
                    || matches!(module.native, Some(NativeModule::Regex))
                        && crate::stdlib_regex::is_regex_function(field)
                    || matches!(module.native, Some(NativeModule::Csv))
                        && crate::stdlib_csv::is_csv_function(field)
                    || matches!(module.native, Some(NativeModule::Base64))
                        && crate::stdlib_base64::is_base64_function(field)
                    || matches!(module.native, Some(NativeModule::Hash))
                        && crate::stdlib_hash::is_hash_function(field)
                    || matches!(module.native, Some(NativeModule::Uuid))
                        && crate::stdlib_uuid::is_uuid_function(field)
                    || matches!(module.native, Some(NativeModule::Color))
                        && crate::stdlib_color::is_color_function(field)
                    || matches!(module.native, Some(NativeModule::Crypto))
                        && crate::stdlib_crypto::is_crypto_function(field)
                    || matches!(module.native, Some(NativeModule::Compress))
                        && crate::stdlib_compress::is_compress_function(field)
                    || matches!(module.native, Some(NativeModule::Image))
                        && crate::stdlib_image::is_image_function(field)
                    || matches!(module.native, Some(NativeModule::Audio))
                        && crate::stdlib_audio::is_audio_function(field)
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
            Value::Object {
                fields,
                blueprint_name,
                ..
            } => {
                if let Some(bp_name) = &blueprint_name {
                    if let Some((owner, field_def)) = self.find_field_def(bp_name, field) {
                        if !self.can_access_member(&owner, field_def.visibility) {
                            return Err(VantaError::new(
                                format!("field `{field}` is private"),
                                1,
                                1,
                            ));
                        }
                        return fields.get(field).cloned().ok_or_else(|| {
                            VantaError::new(format!("object has no field `{field}`"), 1, 1)
                        });
                    }
                    if self.find_method_def(bp_name, field).is_some() {
                        return Err(VantaError::new(
                            format!("cannot read method `{field}` as a field"),
                            1,
                            1,
                        ));
                    }
                }
                fields.get(field).cloned().ok_or_else(|| {
                    VantaError::new(format!("object has no field `{field}`"), 1, 1)
                })
            }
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
                object_val.reject_unknown()?;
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
                        match field.as_str() {
                            "map" | "filter" | "reduce" | "find" | "any" | "all" => {
                                self.call_array_fp(&items, field, values)
                            }
                            _ => crate::stdlib_array::call_array_method(&items, field, &values),
                        }
                    }
                    Value::Map { entries, key_kind } => {
                        let mut values = Vec::with_capacity(args.len());
                        for arg in args {
                            values.push(self.eval_expr(arg)?);
                        }
                        crate::stdlib_map::call_map_method(&entries, key_kind, field, &values)
                    }
                    Value::Object { .. } => {
                        if let Value::Object {
                            blueprint_name: Some(bp_name),
                            ..
                        } = &object_val
                        {
                            let bp_name = bp_name.clone();
                            if field == "constructor" {
                                return Err(VantaError::new(
                                    "cannot call `constructor` as a method; use `BlueprintName(...)`",
                                    1,
                                    1,
                                ));
                            }
                            if let Some((owner, method)) = self.find_method_def(&bp_name, field) {
                                if !self.can_access_member(&owner, method.visibility) {
                                    return Err(VantaError::new(
                                        format!("method `{field}` is private"),
                                        1,
                                        1,
                                    ));
                                }
                                let mut values = Vec::with_capacity(args.len() + 1);
                                values.push(object_val);
                                for arg in args {
                                    values.push(self.eval_expr(arg)?);
                                }
                                // Run as the declaring blueprint so its privates are visible.
                                let previous_bp = self.method_blueprint.replace(owner);
                                let invoke_result =
                                    self.invoke_blueprint_method(&method.function, values);
                                self.method_blueprint = previous_bp;
                                let (returned, mutated_this) = invoke_result?;
                                self.write_back_receiver(object, mutated_this)?;
                                return Ok(returned);
                            }
                        }

                        let Value::Object { fields, .. } = object_val else {
                            unreachable!();
                        };
                        let Some(Value::Function(function)) = fields.get(field) else {
                            return Err(VantaError::new(
                                format!("cannot call member `{field}` on `object`"),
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
                callee_val.reject_unknown()?;
                match &callee_val {
                    Value::Function(function) => {
                        let function = Rc::clone(function);
                        let mut values = Vec::with_capacity(args.len());
                        for arg in args {
                            values.push(self.eval_expr(arg)?);
                        }
                        self.invoke_function_with_values(&function.name, &function, values)
                    }
                    Value::Object {
                        blueprint_name: Some(_),
                        ..
                    } => {
                        let mut values = Vec::with_capacity(args.len());
                        for arg in args {
                            values.push(self.eval_expr(arg)?);
                        }
                        if let Some(result) = self.try_magic_method(&callee_val, "__call__", values)
                        {
                            let (returned, mutated_this) = result?;
                            self.write_back_receiver(other, mutated_this)?;
                            Ok(returned)
                        } else {
                            Err(VantaError::new(
                                format!(
                                    "cannot call value of type `{}`",
                                    callee_val.type_name()
                                ),
                                1,
                                1,
                            ))
                        }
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

        if let Some(NativeModule::Game) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_game::call_game(field, &values);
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

        if let Some(NativeModule::Os) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_os::call_os(field, &values, &self.script_args);
        }

        if let Some(NativeModule::Path) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_path::call_path(field, &values);
        }

        if let Some(NativeModule::Regex) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_regex::call_regex(field, &values);
        }

        if let Some(NativeModule::Csv) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_csv::call_csv(field, &values);
        }

        if let Some(NativeModule::Base64) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_base64::call_base64(field, &values);
        }

        if let Some(NativeModule::Hash) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_hash::call_hash(field, &values, &self.file_path);
        }

        if let Some(NativeModule::Uuid) = native {
            if !crate::stdlib_uuid::is_uuid_function(field) {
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
            return crate::stdlib_uuid::call_uuid(&mut self.rng.borrow_mut(), field, &values);
        }

        if let Some(NativeModule::Color) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_color::call_color(field, &values);
        }

        if let Some(NativeModule::Crypto) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_crypto::call_crypto(field, &values);
        }

        if let Some(NativeModule::Compress) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_compress::call_compress(field, &values);
        }

        if let Some(NativeModule::Image) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_image::call_image(field, &values, &self.file_path);
        }

        if let Some(NativeModule::Audio) = native {
            let mut values = Vec::with_capacity(args.len());
            for arg in args {
                values.push(self.eval_expr(arg)?);
            }
            return crate::stdlib_audio::call_audio(field, &values, &self.file_path);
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

        if self.blueprints.contains_key(callee) {
            return self.construct_blueprint(callee, values);
        }

        if let Some(value) = self.lookup(callee) {
            return match &value {
                Value::Function(function) => {
                    let function = Rc::clone(function);
                    self.invoke_function_with_values(callee, &function, values)
                }
                Value::Object {
                    blueprint_name: Some(_),
                    ..
                } => {
                    if let Some(result) = self.try_magic_method(&value, "__call__", values) {
                        let (returned, mutated_this) = result?;
                        self.write_back_receiver(
                            &Expr::Identifier(callee.to_string()),
                            mutated_this,
                        )?;
                        Ok(returned)
                    } else {
                        Err(VantaError::new(
                            format!("cannot call value of type `{}`", value.type_name()),
                            1,
                            1,
                        ))
                    }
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
                let mut parts = Vec::with_capacity(values.len());
                for value in values {
                    parts.push(self.stringify_value(value)?);
                }
                let line = parts.join(" ");
                writeln!(self.out.borrow_mut(), "{line}")
                    .map_err(|e| VantaError::new(format!("failed to write output: {e}"), 1, 1))?;
                Ok(Some(Value::Null))
            }
            "range" => Ok(Some(builtin_range(values)?)),
            "len" => Ok(Some(self.builtin_len_value(values)?)),
            "str" => Ok(Some(self.builtin_str_value(values)?)),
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
            "all" => Ok(Some(self.builtin_all(values)?)),
            "race" => Ok(Some(self.builtin_race(values)?)),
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

    fn call_array_fp(
        &mut self,
        receiver: &[Value],
        name: &str,
        values: Vec<Value>,
    ) -> Result<Value> {
        match name {
            "map" => self.array_fp_map(receiver, &values),
            "filter" => self.array_fp_filter(receiver, &values),
            "reduce" => self.array_fp_reduce(receiver, &values),
            "find" => self.array_fp_find(receiver, &values),
            "any" => self.array_fp_any(receiver, &values),
            "all" => self.array_fp_all(receiver, &values),
            other => Err(VantaError::new(
                format!("`{other}` is not a method on `array`"),
                1,
                1,
            )),
        }
    }

    fn array_fp_take_fn(method: &str, values: &[Value]) -> Result<Rc<FunctionObject>> {
        expect_arity(method, values, 1, 1)?;
        match &values[0] {
            Value::Function(f) => Ok(Rc::clone(f)),
            other => Err(VantaError::new(
                format!(
                    "`{method}` expected function, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            )),
        }
    }

    fn array_fp_expect_bool(method: &str, value: Value) -> Result<bool> {
        match value {
            Value::Bool(b) => Ok(b),
            other => Err(VantaError::new(
                format!(
                    "`{method}` callback must return `bool`, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            )),
        }
    }

    fn array_fp_map(&mut self, receiver: &[Value], values: &[Value]) -> Result<Value> {
        let function = Self::array_fp_take_fn("map", values)?;
        let mut out = Vec::with_capacity(receiver.len());
        for item in receiver {
            out.push(self.call_function(&function, vec![item.clone()])?);
        }
        Ok(Value::Array(out))
    }

    fn array_fp_filter(&mut self, receiver: &[Value], values: &[Value]) -> Result<Value> {
        let function = Self::array_fp_take_fn("filter", values)?;
        let mut out = Vec::new();
        for item in receiver {
            let pred = self.call_function(&function, vec![item.clone()])?;
            if Self::array_fp_expect_bool("filter", pred)? {
                out.push(item.clone());
            }
        }
        Ok(Value::Array(out))
    }

    fn array_fp_reduce(&mut self, receiver: &[Value], values: &[Value]) -> Result<Value> {
        expect_arity("reduce", values, 2, 2)?;
        let function = match &values[0] {
            Value::Function(f) => Rc::clone(f),
            other => {
                return Err(VantaError::new(
                    format!("`reduce` expected function, got `{}`", other.type_name()),
                    1,
                    1,
                ));
            }
        };
        let mut acc = values[1].clone();
        for item in receiver {
            acc = self.call_function(&function, vec![acc, item.clone()])?;
        }
        Ok(acc)
    }

    fn array_fp_find(&mut self, receiver: &[Value], values: &[Value]) -> Result<Value> {
        let function = Self::array_fp_take_fn("find", values)?;
        for item in receiver {
            let pred = self.call_function(&function, vec![item.clone()])?;
            if Self::array_fp_expect_bool("find", pred)? {
                return Ok(item.clone());
            }
        }
        Ok(Value::Null)
    }

    fn array_fp_any(&mut self, receiver: &[Value], values: &[Value]) -> Result<Value> {
        let function = Self::array_fp_take_fn("any", values)?;
        for item in receiver {
            let pred = self.call_function(&function, vec![item.clone()])?;
            if Self::array_fp_expect_bool("any", pred)? {
                return Ok(Value::Bool(true));
            }
        }
        Ok(Value::Bool(false))
    }

    fn array_fp_all(&mut self, receiver: &[Value], values: &[Value]) -> Result<Value> {
        let function = Self::array_fp_take_fn("all", values)?;
        for item in receiver {
            let pred = self.call_function(&function, vec![item.clone()])?;
            if !Self::array_fp_expect_bool("all", pred)? {
                return Ok(Value::Bool(false));
            }
        }
        Ok(Value::Bool(true))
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
        self.locals = function.captured.clone();
        self.bind_arguments(callee, &function.params, values)?;

        let previous_method_bp = if function.captured_method_blueprint.is_some() {
            let prev = self.method_blueprint.clone();
            self.method_blueprint = function.captured_method_blueprint.clone();
            Some(prev)
        } else {
            None
        };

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

        if let Some(prev) = previous_method_bp {
            self.method_blueprint = prev;
        }
        self.locals = previous_locals;
        let value = result?;
        if function.is_async {
            Ok(Value::promise_ready(value))
        } else {
            Ok(value)
        }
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
                    Rc::new(RefCell::new(Binding {
                        value: Value::Array(rest),
                        mutable: true,
                        declared_type: param
                            .type_annotation
                            .as_ref()
                            .map(|inner| TypeExpr::Array(Box::new(inner.clone()))),
                    })),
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
            } else if let Some(default_expr) = &param.default {
                // Call-time evaluation so defaults can reference earlier params.
                let value = self.eval_expr(default_expr)?;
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
                Rc::new(RefCell::new(Binding {
                    value,
                    mutable: true,
                    declared_type: param.type_annotation.clone(),
                })),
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
            ImportKind::Interface(name) => {
                let def = {
                    let cache = self.modules.borrow();
                    let module = cache.modules.get(&module_key).ok_or_else(|| {
                        VantaError::new(format!("module `{module_key}` is not loaded"), 1, 1)
                    })?;
                    let exports = exported_interface_names(module);
                    if !exports.contains(name) {
                        return Err(VantaError::new(
                            format!("interface `{name}` is not exported by `{path}`"),
                            1,
                            1,
                        ));
                    }
                    module.interfaces.get(name).cloned().ok_or_else(|| {
                        VantaError::new(
                            format!("exported interface `{name}` not found in `{path}`"),
                            1,
                            1,
                        )
                    })?
                };
                self.import_interface(alias, def)?;
            }
            ImportKind::TypeAlias(name) => {
                let ty = {
                    let cache = self.modules.borrow();
                    let module = cache.modules.get(&module_key).ok_or_else(|| {
                        VantaError::new(format!("module `{module_key}` is not loaded"), 1, 1)
                    })?;
                    let exports = exported_type_alias_names(module);
                    if !exports.contains(name) {
                        return Err(VantaError::new(
                            format!("type `{name}` is not exported by `{path}`"),
                            1,
                            1,
                        ));
                    }
                    module.type_aliases.get(name).cloned().ok_or_else(|| {
                        VantaError::new(
                            format!("exported type `{name}` not found in `{path}`"),
                            1,
                            1,
                        )
                    })?
                };
                self.register_type_alias(alias, &ty)?;
            }
        }
        Ok(())
    }

    fn import_interface(&mut self, name: &str, def: InterfaceDef) -> Result<()> {
        if self.interfaces.contains_key(name) {
            return Err(VantaError::new(
                format!("interface `{name}` is already defined"),
                1,
                1,
            ));
        }
        if self.blueprints.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine blueprint `{name}` as interface"),
                1,
                1,
            ));
        }
        if self.enums.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine enum `{name}` as interface"),
                1,
                1,
            ));
        }
        if is_builtin_type_name(name) {
            return Err(VantaError::new(
                format!("cannot redefine builtin type `{name}` as interface"),
                1,
                1,
            ));
        }
        if self.type_aliases.contains_key(name) {
            return Err(VantaError::new(
                format!("cannot redefine type alias `{name}` as interface"),
                1,
                1,
            ));
        }
        self.interfaces.insert(name.to_string(), def);
        Ok(())
    }

    fn validate_exported_type_dependencies(&self) -> Result<()> {
        let exported_ifaces = self.current_exported_interface_names();
        let exported_types = self.current_exported_type_alias_names();

        for name in &exported_types {
            let Some(ty) = self.type_aliases.get(name) else {
                continue;
            };
            for dep in named_type_refs(ty) {
                if is_builtin_type_name(&dep) {
                    continue;
                }
                let is_local_iface = self.interfaces.contains_key(&dep);
                let is_local_alias = self.type_aliases.contains_key(&dep);
                if !is_local_iface && !is_local_alias {
                    continue;
                }
                let dep_exported = exported_ifaces.contains(&dep) || exported_types.contains(&dep);
                if !dep_exported {
                    return Err(VantaError::new(
                        format!(
                            "exported type `{name}` references unexported type `{dep}`; export it too"
                        ),
                        1,
                        1,
                    ));
                }
            }
        }

        for name in &exported_ifaces {
            let Some(def) = self.interfaces.get(name) else {
                continue;
            };
            for (_, field_ty) in &def.fields {
                for dep in named_type_refs(field_ty) {
                    if is_builtin_type_name(&dep) {
                        continue;
                    }
                    let is_local_iface = self.interfaces.contains_key(&dep);
                    let is_local_alias = self.type_aliases.contains_key(&dep);
                    if !is_local_iface && !is_local_alias {
                        continue;
                    }
                    let dep_exported =
                        exported_ifaces.contains(&dep) || exported_types.contains(&dep);
                    if !dep_exported {
                        return Err(VantaError::new(
                            format!(
                                "exported interface `{name}` references unexported type `{dep}`; export it too"
                            ),
                            1,
                            1,
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn current_exported_interface_names(&self) -> HashSet<String> {
        let mut names = self.explicit_interface_exports.clone();
        match self.export_filter {
            ExportFilter::All | ExportFilter::Interfaces => {
                names.extend(self.interfaces.keys().cloned());
            }
            _ => {}
        }
        names
    }

    fn current_exported_type_alias_names(&self) -> HashSet<String> {
        let mut names = self.explicit_type_exports.clone();
        match self.export_filter {
            ExportFilter::All | ExportFilter::Types => {
                names.extend(self.type_aliases.keys().cloned());
            }
            _ => {}
        }
        names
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
            crate::stdlib_game::GAME_MODULE_KEY => ModuleData::native_game(),
            crate::stdlib_chess::CHESS_MODULE_KEY => ModuleData::native_chess(),
            crate::stdlib_graph::GRAPH_MODULE_KEY => ModuleData::native_graph(),
            crate::stdlib_rest::REST_MODULE_KEY => ModuleData::native_rest(),
            crate::stdlib_sqlite::SQLITE_MODULE_KEY => ModuleData::native_sqlite(),
            crate::stdlib_fs::FS_MODULE_KEY => ModuleData::native_fs(),
            crate::stdlib_stats::STATS_MODULE_KEY => ModuleData::native_stats(),
            crate::stdlib_os::OS_MODULE_KEY => ModuleData::native_os(),
            crate::stdlib_path::PATH_MODULE_KEY => ModuleData::native_path(),
            crate::stdlib_regex::REGEX_MODULE_KEY => ModuleData::native_regex(),
            crate::stdlib_csv::CSV_MODULE_KEY => ModuleData::native_csv(),
            crate::stdlib_base64::BASE64_MODULE_KEY => ModuleData::native_base64(),
            crate::stdlib_hash::HASH_MODULE_KEY => ModuleData::native_hash(),
            crate::stdlib_uuid::UUID_MODULE_KEY => ModuleData::native_uuid(),
            crate::stdlib_color::COLOR_MODULE_KEY => ModuleData::native_color(),
            crate::stdlib_crypto::CRYPTO_MODULE_KEY => ModuleData::native_crypto(),
            crate::stdlib_compress::COMPRESS_MODULE_KEY => ModuleData::native_compress(),
            crate::stdlib_image::IMAGE_MODULE_KEY => ModuleData::native_image(),
            crate::stdlib_audio::AUDIO_MODULE_KEY => ModuleData::native_audio(),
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
            blueprints: HashMap::new(),
            enums: HashMap::new(),
            type_aliases: HashMap::new(),
            method_blueprint: None,
            rng: Rc::clone(&self.rng),
            script_args: Rc::clone(&self.script_args),
            function_depth: 0,
            loop_depth: 0,
            file_path: resolved.clone(),
            module_key: module_key.clone(),
            modules: Rc::clone(&self.modules),
            export_filter: ExportFilter::None,
            explicit_exports: HashSet::new(),
            explicit_interface_exports: HashSet::new(),
            explicit_type_exports: HashSet::new(),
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
        "game" => Some(crate::stdlib_game::GAME_MODULE_KEY),
        "chess" => Some(crate::stdlib_chess::CHESS_MODULE_KEY),
        "graph" => Some(crate::stdlib_graph::GRAPH_MODULE_KEY),
        "rest" => Some(crate::stdlib_rest::REST_MODULE_KEY),
        "sqlite" => Some(crate::stdlib_sqlite::SQLITE_MODULE_KEY),
        "fs" => Some(crate::stdlib_fs::FS_MODULE_KEY),
        "stats" => Some(crate::stdlib_stats::STATS_MODULE_KEY),
        "os" => Some(crate::stdlib_os::OS_MODULE_KEY),
        "path" => Some(crate::stdlib_path::PATH_MODULE_KEY),
        "regex" => Some(crate::stdlib_regex::REGEX_MODULE_KEY),
        "csv" => Some(crate::stdlib_csv::CSV_MODULE_KEY),
        "base64" => Some(crate::stdlib_base64::BASE64_MODULE_KEY),
        "hash" => Some(crate::stdlib_hash::HASH_MODULE_KEY),
        "uuid" => Some(crate::stdlib_uuid::UUID_MODULE_KEY),
        "color" => Some(crate::stdlib_color::COLOR_MODULE_KEY),
        "crypto" => Some(crate::stdlib_crypto::CRYPTO_MODULE_KEY),
        "compress" => Some(crate::stdlib_compress::COMPRESS_MODULE_KEY),
        "image" => Some(crate::stdlib_image::IMAGE_MODULE_KEY),
        "audio" => Some(crate::stdlib_audio::AUDIO_MODULE_KEY),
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

fn named_type_refs(ty: &TypeExpr) -> Vec<String> {
    match ty {
        TypeExpr::Named(name) => vec![name.clone()],
        TypeExpr::Array(inner) => named_type_refs(inner),
        TypeExpr::Map { key, value } => {
            let mut names = named_type_refs(key);
            names.extend(named_type_refs(value));
            names
        }
        TypeExpr::Tuple(items) | TypeExpr::Union(items) => {
            items.iter().flat_map(named_type_refs).collect()
        }
    }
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
                | NativeModule::Game
                | NativeModule::Chess
                | NativeModule::Graph
                | NativeModule::Rest
                | NativeModule::Sqlite
                | NativeModule::Fs
                | NativeModule::Stats
                | NativeModule::Os
                | NativeModule::Path
                | NativeModule::Regex
                | NativeModule::Csv
                | NativeModule::Base64
                | NativeModule::Hash
                | NativeModule::Uuid
                | NativeModule::Color
                | NativeModule::Crypto
                | NativeModule::Compress
                | NativeModule::Image
                | NativeModule::Audio,
        )
    ) {
        return module.explicit_exports.clone();
    }

    let mut names = module.explicit_exports.clone();
    match module.export_filter {
        ExportFilter::None | ExportFilter::Interfaces | ExportFilter::Types => {}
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

fn exported_interface_names(module: &ModuleData) -> HashSet<String> {
    if module.native.is_some() {
        return HashSet::new();
    }
    let mut names = module.explicit_interface_exports.clone();
    match module.export_filter {
        ExportFilter::All | ExportFilter::Interfaces => {
            names.extend(module.interfaces.keys().cloned());
        }
        _ => {}
    }
    names
}

fn exported_type_alias_names(module: &ModuleData) -> HashSet<String> {
    if module.native.is_some() {
        return HashSet::new();
    }
    let mut names = module.explicit_type_exports.clone();
    match module.export_filter {
        ExportFilter::All | ExportFilter::Types => {
            names.extend(module.type_aliases.keys().cloned());
        }
        _ => {}
    }
    names
}

const BUILTIN_NAMES: &[&str] = &[
    "print", "range", "len", "str", "int", "float", "type", "read", "input", "eval", "all", "race",
    "__name__",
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
        Value::Map { entries, .. } => Ok(Value::Number(entries.len() as i64)),
        Value::String(s) => Ok(Value::Number(s.chars().count() as i64)),
        other => Err(VantaError::new(
            format!(
                "`len` requires array, tuple, map, or string, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn convert_to_int(value: Value) -> Result<Value> {
    match value {
        Value::Number(n) => Ok(Value::Number(n)),
        Value::Float(n) => {
            if !n.is_finite() {
                return Err(VantaError::new(
                    format!("cannot convert `{}` to `int`", format_float(n)),
                    1,
                    1,
                ));
            }
            Ok(Value::Number(n as i64))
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

fn convert_to_float(value: Value) -> Result<Value> {
    match value {
        Value::Float(n) => Ok(Value::Float(n)),
        Value::Number(n) => Ok(Value::Float(n as f64)),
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

fn convert_to_bool(value: Value) -> Result<Value> {
    match value {
        Value::Bool(b) => Ok(Value::Bool(b)),
        Value::Number(n) => Ok(Value::Bool(n != 0)),
        Value::Float(n) => Ok(Value::Bool(n != 0.0)),
        other => Err(VantaError::new(
            format!("cannot convert `{}` to `bool`", other.type_name()),
            1,
            1,
        )),
    }
}

fn builtin_int(values: &[Value]) -> Result<Value> {
    expect_arity("int", values, 1, 1)?;
    convert_to_int(values[0].clone())
}

fn builtin_float(values: &[Value]) -> Result<Value> {
    expect_arity("float", values, 1, 1)?;
    convert_to_float(values[0].clone())
}

fn builtin_type(values: &[Value]) -> Result<Value> {
    expect_arity("type", values, 1, 1)?;
    Ok(Value::String(values[0].runtime_type_name()))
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

enum LValueSeg {
    Field(String),
    Index(Expr),
}

fn lvalue_path(object: &Expr) -> Result<(String, Vec<LValueSeg>)> {
    let mut path = Vec::new();
    let mut current = object;
    loop {
        match current {
            Expr::Identifier(name) => {
                path.reverse();
                return Ok((name.clone(), path));
            }
            Expr::Member {
                object: inner,
                field,
            } => {
                path.push(LValueSeg::Field(field.clone()));
                current = inner;
            }
            Expr::Index {
                object: inner,
                index,
            } => {
                path.push(LValueSeg::Index((**index).clone()));
                current = inner;
            }
            _ => {
                return Err(VantaError::new(
                    "index assignment target must start with a variable",
                    1,
                    1,
                ));
            }
        }
    }
}

fn map_key_kind_from_type(ty: &TypeExpr) -> Result<MapKeyKind> {
    match ty {
        TypeExpr::Named(name) if name == "string" => Ok(MapKeyKind::String),
        TypeExpr::Named(name) if name == "int" => Ok(MapKeyKind::Int),
        other => Err(VantaError::new(
            format!(
                "map key type must be `string` or `int`, got `{}`",
                format_type(other)
            ),
            1,
            1,
        )),
    }
}

fn index_value(object: &Value, index: &Value) -> Result<Value> {
    object.reject_unknown()?;
    index.reject_unknown()?;

    if let Value::Map { entries, .. } = object {
        let key = value_to_map_key(index)?;
        return entries.get(&key).cloned().ok_or_else(|| {
            VantaError::new(
                format!("map has no key `{}`", index.display()),
                1,
                1,
            )
        });
    }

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

fn expect_magic_bool(method: &str, value: Value) -> Result<bool> {
    match value {
        Value::Bool(b) => Ok(b),
        other => Err(VantaError::new(
            format!("`{method}` must return `bool`, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn eval_binary(op: BinaryOp, left: &Value, right: &Value) -> Result<Value> {
    match op {
        BinaryOp::And | BinaryOp::Or | BinaryOp::NullCoalesce => {
            unreachable!("logical/nullish ops are short-circuited in eval_expr")
        }
        BinaryOp::In => unreachable!("`in` is handled in eval_binary_op"),
        BinaryOp::EqualEqual => {
            Ok(Value::Bool(values_equal(left.peel_unknown(), right.peel_unknown())))
        }
        BinaryOp::BangEqual => {
            Ok(Value::Bool(!values_equal(left.peel_unknown(), right.peel_unknown())))
        }
        BinaryOp::Greater
        | BinaryOp::GreaterEqual
        | BinaryOp::Less
        | BinaryOp::LessEqual => {
            left.reject_unknown()?;
            right.reject_unknown()?;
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
        BinaryOp::Add
        | BinaryOp::Sub
        | BinaryOp::Mul
        | BinaryOp::Div
        | BinaryOp::FloorDiv
        | BinaryOp::Mod
        | BinaryOp::Pow => {
            left.reject_unknown()?;
            right.reject_unknown()?;
            match op {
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
            _ => unreachable!("non-arithmetic op in arithmetic arm"),
            }
        }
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
        BinaryOp::In => "in",
        BinaryOp::And => "and",
        BinaryOp::Or => "or",
        BinaryOp::NullCoalesce => "??",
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
    fn array_and_object_spread() {
        let source = r#"
var xs = [1, 2, 3]
print([...xs, 4])
print([0, ...xs])
print([...(1, 2), 3])

var obj = { a: 1, b: 2 }
print({ ...obj, x: 1 })
print({ ...obj, a: 9 })
print({ x: 0, ...obj })
"#;
        assert_eq!(
            run(source),
            "[1, 2, 3, 4]\n[0, 1, 2, 3]\n[1, 2, 3]\n{a: 1, b: 2, x: 1}\n{a: 9, b: 2}\n{a: 1, b: 2, x: 0}\n"
        );

        assert!(run_err("print([...1])").contains("cannot spread `int` in array literal"));
        assert!(run_err(r#"print({ ..."no" })"#).contains("cannot spread `string` in object literal"));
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
    fn global_var_and_const_from_function() {
        let source = r#"
func setup() {
  global var x = 10
  global const y = 20
}
setup()
print(x, y)
"#;
        assert_eq!(run(source), "10 20\n");
    }

    #[test]
    fn global_modify_updates_global_not_local() {
        let source = r#"
var x = 1
func bump() {
  var x = 99
  global modify x = 2
  print(x)
}
bump()
print(x)
"#;
        assert_eq!(run(source), "99\n2\n");
    }

    #[test]
    fn global_modify_undefined() {
        let source = r#"
func f() {
  global modify missing = 1
}
f()
"#;
        assert!(run_err(source).contains("undefined variable `missing`"));
    }

    #[test]
    fn global_modify_const() {
        let source = r#"
const x = 1
func f() {
  global modify x = 2
}
f()
"#;
        assert!(run_err(source).contains("cannot assign to const `x`"));
    }

    #[test]
    fn global_const_cannot_redeclare() {
        let source = r#"
const x = 1
func f() {
  global const x = 2
}
f()
"#;
        assert!(run_err(source).contains("cannot redeclare const `x`"));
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
    fn nullish_coalescing() {
        let source = r#"
print(null ?? 10)
print(0 ?? 10)
print(False ?? True)
print("hi" ?? "bye")
print((null ?? null) ?? "fallback")
func boom() {
  print("boom")
  return 1
}
print(5 ?? boom())
print(null ?? boom())
"#;
        assert_eq!(
            run(source),
            "10\n0\nFalse\nhi\nfallback\n5\nboom\n1\n"
        );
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
    fn default_param_values() {
        let source = r#"
func hello(title = "Hi", name: string = "world") {
  return title + ", " + name
}
print(hello())
print(hello("Hello"))
print(hello("Hey", "Ada"))

func pair(a, b = a) {
  return str(a) + ":" + str(b)
}
print(pair(3))
print(pair(3, 9))

print(((x = 1) => x + 1)())
print(((x = 1) => x + 1)(10))
"#;
        assert_eq!(
            run(source),
            "Hi, world\nHello, world\nHey, Ada\n3:3\n3:9\n2\n11\n"
        );

        let parse_err = |src: &str| {
            Parser::new(Lexer::new(src).tokenize().unwrap())
                .parse()
                .unwrap_err()
                .message
        };
        assert!(parse_err(
            r#"
func bad(title? = "Hi") { return title }
"#
        )
        .contains("cannot also have a default"));
        assert!(parse_err(
            r#"
func bad(args* = []) { }
"#
        )
        .contains("variadic parameter cannot have a default"));
        assert!(parse_err(
            r#"
func bad(a = 1, b) { }
"#
        )
        .contains("required parameter cannot follow an optional"));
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

    #[test]
    fn like_converts_primitives() {
        let source = r#"
print(10 like string)
print("10" like int)
print(3.5 like int)
print(1 like float)
print(0 like bool)
print(2 like bool)
print(True like bool)
print("10" like int like string)
"#;
        assert_eq!(run(source), "10\n10\n3\n1.0\nFalse\nTrue\nTrue\n10\n");
    }

    #[test]
    fn like_conversion_failure() {
        assert!(run_err(r#"print("nope" like int)"#).contains("cannot convert string `nope` to `int`"));
        assert!(run_err(r#"print("x" like bool)"#).contains("cannot convert `string` to `bool`"));
    }

    #[test]
    fn string_interpolation_basic() {
        let source = r#"
var name = "Vanta"
print(f"Hello, {name}!")
print(f"sum={1 + 2}")
print(f"literal {{braces}}")
print("plain {name}")
"#;
        assert_eq!(
            run(source),
            "Hello, Vanta!\nsum=3\nliteral {braces}\nplain {name}\n"
        );
    }

    #[test]
    fn string_interpolation_coerces_like_plus() {
        let source = r#"
print(f"n={1}")
print(f"b={True}")
print(f"z={null}")
"#;
        assert_eq!(run(source), "n=1\nb=True\nz=null\n");
    }

    #[test]
    fn string_interpolation_uses_str_method() {
        let source = r#"
blueprint Box {
  public var n: int = 0
  public func constructor(this, n: int) { this.n = n }
  public func __str__(this) -> string { return "A(" + str(this.n) + ")" }
}
var b = Box(7)
print(f"box={b}")
"#;
        assert_eq!(run(source), "box=A(7)\n");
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
    fn export_and_import_interface_and_type_alias() {
        let dir = std::env::temp_dir().join(format!("vanta_mod_types_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        write_module(
            &dir,
            "lib.vnt",
            r#"
export interface Point {
  x: int
  y: int
}
export type Id = string | int
"#,
        );
        let main = write_module(
            &dir,
            "main.vnt",
            r#"
import i:Point from "lib"
import t:Id from "lib" as Ident
var p: Point = { x: 1, y: 2 }
print(p.x, p.y)
var id: Ident = "ada"
print(id)
id = 7
print(id)
"#,
        );
        assert_eq!(run_file(&main), "1 2\nada\n7\n");

        let sealed = write_module(
            &dir,
            "sealed.vnt",
            r#"
import i:Point from "lib"
var p: Point = { x: 1, y: 2, z: 3 }
"#,
        );
        assert!(run_file_err(&sealed).contains("unexpected field"));

        let missing = write_module(
            &dir,
            "missing.vnt",
            r#"
import i:Missing from "lib"
"#,
        );
        assert!(run_file_err(&missing).contains("not exported"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_star_includes_interfaces_and_types() {
        let dir = std::env::temp_dir().join(format!("vanta_mod_types_star_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        write_module(
            &dir,
            "lib.vnt",
            r#"
interface Point {
  x: int
  y: int
}
type Id = string | int
export *
"#,
        );
        let main = write_module(
            &dir,
            "main.vnt",
            r#"
import i:Point from "lib"
import t:Id from "lib"
var p: Point = { x: 3, y: 4 }
var id: Id = 9
print(p.x, p.y, id)
"#,
        );
        assert_eq!(run_file(&main), "3 4 9\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_type_requires_exported_dependencies() {
        let dir = std::env::temp_dir().join(format!("vanta_mod_types_dep_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let lib = write_module(
            &dir,
            "lib.vnt",
            r#"
interface Point {
  x: int
  y: int
}
export type Points = Point[]
"#,
        );
        assert!(run_file_err(&lib).contains("unexported type `Point`"));

        write_module(
            &dir,
            "ok.vnt",
            r#"
export interface Point {
  x: int
  y: int
}
export type Points = Point[]
"#,
        );
        let main = write_module(
            &dir,
            "main.vnt",
            r#"
import i:Point from "ok"
import t:Points from "ok"
var pts: Points = [{ x: 1, y: 2 }]
print(pts[0].x)
"#,
        );
        assert_eq!(run_file(&main), "1\n");

        write_module(
            &dir,
            "named.vnt",
            r#"
interface Local {
  n: int
}
export Local
"#,
        );
        let named_main = write_module(
            &dir,
            "named_main.vnt",
            r#"
import i:Local from "named"
var o: Local = { n: 5 }
print(o.n)
"#,
        );
        assert_eq!(run_file(&named_main), "5\n");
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
    fn enums_members_and_type_check() {
        let source = r#"
enum Color = {
  Red = "Red",
  Blue,
  Green,
}

var c: Color = Color.Red
print(c)
print(Color.Blue)
print(Color.Green)
print(c == "Red")

match Color.Blue {
  case Color.Red { print("red") }
  case Color.Blue { print("blue") }
  default { print("other") }
}
"#;
        assert_eq!(run(source), "Red\nBlue\nGreen\nTrue\nblue\n");
        assert!(run_err(
            r#"
enum Color = { Red, Blue }
var c: Color = "Nope"
"#
        )
        .contains("type mismatch"));
        assert!(run_err(
            r#"
enum Color = { Red }
Color.Red = "x"
"#
        )
        .contains("cannot assign to const"));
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
func hidden() {
  return 1
}
"#,
        );
        let missing = write_module(
            &dir,
            "missing.vnt",
            r#"
import hidden from "lib" as p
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
    fn blueprint_construct_method_and_type() {
        let source = r#"
blueprint Counter {
  private var value: int = 0

  public func constructor(this, start: int) {
    this.value = start
  }

  public func inc(this) {
    this.value += 1
  }

  public func get(this) -> int {
    return this.value
  }
}

var c: Counter = Counter(10)
c.inc()
print(c.get())
print(type(c))
"#;
        assert_eq!(run(source), "11\nCounter\n");
    }

    #[test]
    fn blueprint_private_field_denied_outside() {
        let source = r#"
blueprint Box {
  private var n: int = 0
  public func constructor(this) {}
}
var b = Box()
print(b.n)
"#;
        assert!(run_err(source).contains("field `n` is private"));
    }

    #[test]
    fn blueprint_inheritance_super_and_open_private() {
        let source = r#"
blueprint ParentCounter {
  private var value: int = 0
  public func constructor(this, start: int) {
    this.value = start
  }
  public func get(this) -> int {
    return this.value
  }
}

blueprint Counter(ParentCounter:*) {
  public func constructor(this, start: int) {
    super(this, start)
  }
  public func inc(this) {
    this.value += 1
  }
}

var c: ParentCounter = Counter(10)
c.inc()
print(c.get())
print(type(c))
"#;
        assert_eq!(run(source), "11\nCounter\n");
    }

    #[test]
    fn blueprint_inheritance_private_denied_without_star() {
        let source = r#"
blueprint Parent {
  private var value: int = 0
  public func constructor(this) {}
}

blueprint Child(Parent) {
  public func constructor(this) {
    super(this)
  }
  public func bump(this) {
    this.value += 1
  }
}

var c = Child()
c.bump()
"#;
        assert!(run_err(source).contains("field `value` is private"));
    }

    #[test]
    fn blueprint_unknown_parent_errors() {
        let source = r#"
blueprint Child(Missing) {
  public func constructor(this) {}
}
"#;
        assert!(run_err(source).contains("unknown parent blueprint `Missing`"));
    }

    #[test]
    fn data_blueprint_construct_optional_and_inherit() {
        let source = r#"
data blueprint Point(x: int*, y: int*)
data blueprint NamedPoint(z: int*, label?: string*)[Point:*]

var p = NamedPoint(1, 2, 3, "hi")
print(p.x)
print(p.z)
print(p.label)

var q = NamedPoint(10, 20, 30)
print(q.label)
print(type(q))
"#;
        assert_eq!(run(source), "1\n3\nhi\nnull\nNamedPoint\n");
    }

    #[test]
    fn data_blueprint_cannot_extend_normal() {
        let source = r#"
blueprint Normal {
  public func constructor(this) {}
}
data blueprint Child(x: int*)[Normal]
"#;
        assert!(run_err(source).contains("only inherit from a data blueprint"));
    }

    #[test]
    fn normal_blueprint_can_extend_data() {
        let source = r#"
data blueprint Point(x: int*, y: int*)
blueprint Dot(Point:*) {
  public func constructor(this, x: int, y: int) {
    super(this, x, y)
  }
  public func sum(this) -> int {
    return this.x + this.y
  }
}
var d = Dot(3, 4)
print(d.sum())
"#;
        assert_eq!(run(source), "7\n");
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

    fn run_file_with_args(path: &std::path::Path, args: Vec<String>) -> String {
        let source = std::fs::read_to_string(path).unwrap();
        let mut buf = Vec::new();
        Interpreter::with_writer_path_and_args(&mut buf, path.to_path_buf(), args)
            .interpret(&Parser::new(Lexer::new(&source).tokenize().unwrap()).parse().unwrap())
            .unwrap();
        String::from_utf8(buf).unwrap()
    }

    #[test]
    fn os_stdlib_module() {
        let dir = std::env::temp_dir().join(format!("vanta_os_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let main = write_module(
            &dir,
            "main.vnt",
            r#"
import os from "os"
print(os.platform())
print(os.arch())
print(os.sep())
print(len(os.cwd()) > 0)
print(len(os.home()) > 0)
print(len(os.temp_dir()) > 0)
print(os.env("VANTA_OS_TEST_MISSING"))
print(os.env("VANTA_OS_TEST_MISSING", "fallback"))
os.set_env("VANTA_OS_TEST_KEY", "hello")
print(os.env("VANTA_OS_TEST_KEY"))
os.unset_env("VANTA_OS_TEST_KEY")
print(os.env("VANTA_OS_TEST_KEY"))
print(os.args())
"#,
        );

        let out = run_file_with_args(
            &main,
            vec!["alpha".into(), "beta".into()],
        );
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], std::env::consts::OS);
        assert_eq!(lines[1], std::env::consts::ARCH);
        assert_eq!(lines[2], std::path::MAIN_SEPARATOR.to_string());
        assert_eq!(lines[3], "True");
        assert_eq!(lines[4], "True");
        assert_eq!(lines[5], "True");
        assert_eq!(lines[6], "null");
        assert_eq!(lines[7], "fallback");
        assert_eq!(lines[8], "hello");
        assert_eq!(lines[9], "null");
        assert_eq!(lines[10], "[alpha, beta]");

        let chdir = write_module(
            &dir,
            "chdir.vnt",
            r#"
import os from "os"
os.chdir(".")
print(len(os.cwd()) > 0)
"#,
        );
        assert_eq!(run_file(&chdir), "True\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn path_stdlib_module() {
        let source = r#"
import path from "path"
print(path.join("a", "b", "c.txt"))
print(path.basename("/tmp/c.txt"))
print(path.dirname("/tmp/c.txt"))
print(path.ext("c.txt"))
print(path.stem("c.txt"))
print(path.normalize("a/./b/../c"))
print(path.is_abs("/tmp"))
print(path.is_abs("tmp"))
print(path.relative("a/b", "a/b/c/d"))
print(path.split("/tmp/c.txt"))
print(path.splitext("/tmp/c.txt"))
print(path.sep())
print(path.is_abs(path.abs(".")))
print(path.normalize("/a/../b"))
"#;
        let out = run(source);
        let lines: Vec<&str> = out.lines().collect();
        let sep = std::path::MAIN_SEPARATOR.to_string();
        assert_eq!(lines[0], format!("a{sep}b{sep}c.txt"));
        assert_eq!(lines[1], "c.txt");
        assert_eq!(lines[2], "/tmp");
        assert_eq!(lines[3], ".txt");
        assert_eq!(lines[4], "c");
        assert_eq!(lines[5], format!("a{sep}c"));
        assert_eq!(lines[6], "True");
        assert_eq!(lines[7], "False");
        assert_eq!(lines[8], format!("c{sep}d"));
        assert_eq!(lines[9], "[/tmp, c.txt]");
        assert_eq!(lines[10], "[/tmp/c, .txt]");
        assert_eq!(lines[11], sep);
        assert_eq!(lines[12], "True");
        assert_eq!(lines[13], "/b");
    }

    #[test]
    fn regex_stdlib_module() {
        let source = r#"
import regex from "regex"
print(regex.test("\\d+", "abc123"))
print(regex.test("\\d+", "abc"))
var m = regex.find("(\\w+)@(\\w+)", "hi a@b there")
print(m.matched)
print(m.start)
print(m.end)
print(m.groups)
print(regex.find("xyz", "nope"))
print(regex.findall("\\w+", "one two three"))
var hits = regex.finditer("(\\d+)", "a1 b22")
print(len(hits))
print(hits[0].matched)
print(hits[1].groups)
print(regex.replace("\\s+", "a  b  c", "_"))
print(regex.replace("\\s+", "a  b  c", "_", 1))
print(regex.split(",", "a,b,c"))
print(regex.split(",", "a,b,c", 1))
print(regex.escape("a+b?"))
"#;
        assert_eq!(
            run(source),
            "True\nFalse\na@b\n3\n6\n[a, b]\nnull\n[one, two, three]\n2\n1\n[22]\na_b_c\na_b  c\n[a, b, c]\n[a, b,c]\na\\+b\\?\n"
        );

        let err = run_err(
            r#"
import regex from "regex"
regex.find("(", "x")
"#,
        );
        assert!(err.contains("invalid pattern"));
    }

    #[test]
    fn csv_stdlib_module() {
        let source = r#"
import csv from "csv"
var rows = csv.parse("a,b\n1,2\n3,4")
print(rows)
print(csv.stringify(rows))
var people = csv.parse("name,age\nAda,36\nBob,42", True)
print(people[0].name)
print(people[1].age)
print(csv.stringify(people))
var quoted = csv.parse("x,y\n\"hello, world\",ok")
print(quoted[1][0])
print(csv.valid("a,b\n1,2"))
print(csv.valid("\"unterminated"))
var empty_hdr = csv.parse(",age\n1,2", True)
print(empty_hdr[0].col_0)
print(empty_hdr[0].age)
"#;
        // stringify ends with a trailing newline, so print() yields a blank line after each.
        assert_eq!(
            run(source),
            "[[a, b], [1, 2], [3, 4]]\na,b\n1,2\n3,4\n\nAda\n42\nage,name\n36,Ada\n42,Bob\n\nhello, world\nTrue\nTrue\n1\n2\n"
        );

        let err = run_err(
            r#"
import csv from "csv"
csv.stringify(1)
"#,
        );
        assert!(err.contains("csv.stringify"));
    }

    #[test]
    fn base64_stdlib_module() {
        let source = r#"
import base64 from "base64"
print(base64.encode("hello"))
print(base64.decode("aGVsbG8="))
print(base64.decode(base64.encode("VantaScript")))
print(base64.url_encode("hello?"))
print(base64.url_decode(base64.url_encode("hello?")))
"#;
        assert_eq!(
            run(source),
            "aGVsbG8=\nhello\nVantaScript\naGVsbG8_\nhello?\n"
        );

        let err = run_err(
            r#"
import base64 from "base64"
base64.decode("!!!")
"#,
        );
        assert!(err.contains("base64.decode"));
    }

    #[test]
    fn color_stdlib_module() {
        let source = r##"
import color from "color"
var green = color.rgb(34, 197, 94)
print(green)
print(color.hex("#22c55e"))
print(color.hex("22C55E"))
print(color.to_hex(green))
print(color.channels(green))
print(color.lerp(0x000000, 0xffffff, 0.5))
print(color.letter("b"))
print(color.cycle(0))
print(color.cycle(10))
"##;
        assert_eq!(
            run(source),
            "2278750\n2278750\n2278750\n#22c55e\n{b: 94, g: 197, r: 34}\n8421504\n2062260\n2062260\n2062260\n"
        );

        let err = run_err(
            r#"
import color from "color"
color.rgb(1, 2)
"#,
        );
        assert!(err.contains("color.rgb"));

        let err_type = run_err(
            r#"
import color from "color"
color.hex(1)
"#,
        );
        assert!(err_type.contains("color.hex"));

        let err_channel = run_err(
            r#"
import color from "color"
color.rgb(0, 0, 256)
"#,
        );
        assert!(err_channel.contains("color.rgb"));
    }

    #[test]
    fn uuid_stdlib_module() {
        let source = r#"
import uuid from "uuid"
import random from "random"
random.seed(1)
var id = uuid.v4()
print(len(id))
print(id[8])
print(id[13])
print(id[18])
print(id[23])
print(id[14])
print(id[19] == "8" or id[19] == "9" or id[19] == "a" or id[19] == "b")
print(uuid.nil())
print(uuid.valid(uuid.nil()))
print(uuid.valid("ABCDEF01-2345-6789-ABCD-EF0123456789"))
print(uuid.valid("not-a-uuid"))
print(uuid.valid("00000000-0000-0000-0000-00000000000"))
"#;
        assert_eq!(
            run(source),
            "36\n-\n-\n-\n-\n4\nTrue\n00000000-0000-0000-0000-000000000000\nTrue\nTrue\nFalse\nFalse\n"
        );

        let err = run_err(
            r#"
import uuid from "uuid"
uuid.v4(1)
"#,
        );
        assert!(err.contains("uuid.v4"));

        let err_type = run_err(
            r#"
import uuid from "uuid"
uuid.valid(1)
"#,
        );
        assert!(err_type.contains("uuid.valid"));
    }

    #[test]
    fn hash_stdlib_module() {
        let source = r#"
import hash from "hash"
print(hash.sha256("hello"))
print(hash.md5("hello"))
"#;
        assert_eq!(
            run(source),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824\n5d41402abc4b2a76b9719d911017c592\n"
        );

        let dir = std::env::temp_dir().join(format!("vanta_hash_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let main = write_module(
            &dir,
            "main.vnt",
            r#"
import hash from "hash"
import fs from "fs"
fs.write("note.txt", "hello")
print(hash.file_hash("note.txt"))
print(hash.file_hash("note.txt", "md5"))
print(hash.file_hash("note.txt", "sha256"))
"#,
        );
        assert_eq!(
            run_file(&main),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824\n5d41402abc4b2a76b9719d911017c592\n2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824\n"
        );

        let err_algo = write_module(
            &dir,
            "err_algo.vnt",
            r#"
import hash from "hash"
import fs from "fs"
fs.write("note.txt", "hello")
hash.file_hash("note.txt", "sha1")
"#,
        );
        assert!(run_file_err(&err_algo).contains("unknown algo"));

        let err_missing = write_module(
            &dir,
            "err_missing.vnt",
            r#"
import hash from "hash"
hash.file_hash("missing.txt")
"#,
        );
        assert!(run_file_err(&err_missing).contains("hash.file_hash"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crypto_stdlib_module() {
        let source = r#"
import crypto from "crypto"
var key = crypto.key()
print(len(key))
var sealed = crypto.encrypt(key, "hello")
print(crypto.decrypt(key, sealed))
print(crypto.hmac_sha256("key", "The quick brown fox jumps over the lazy dog"))
print(len(crypto.random(16)))
print(len(crypto.random(0)))
"#;
        let out = run(source);
        let lines: Vec<&str> = out.trim_end().split('\n').collect();
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0], "64");
        assert_eq!(lines[1], "hello");
        assert_eq!(
            lines[2],
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
        assert_eq!(lines[3], "32");
        assert_eq!(lines[4], "0");

        assert!(run_err(
            r#"
import crypto from "crypto"
crypto.key(1)
"#
        )
        .contains("crypto.key"));

        assert!(run_err(
            r#"
import crypto from "crypto"
crypto.random("x")
"#
        )
        .contains("crypto.random"));

        assert!(run_err(
            r#"
import crypto from "crypto"
crypto.encrypt("abcd", "hello")
"#
        )
        .contains("64 hex characters"));

        assert!(run_err(
            r#"
import crypto from "crypto"
var key = crypto.key()
var sealed = crypto.encrypt(key, "hello")
crypto.decrypt(key, "!!!")
"#
        )
        .contains("Base64"));

        assert!(run_err(
            r#"
import crypto from "crypto"
var key = crypto.key()
var sealed = crypto.encrypt(key, "hello")
var other = crypto.key()
crypto.decrypt(other, sealed)
"#
        )
        .contains("authentication failed"));
    }

    #[test]
    fn image_stdlib_module() {
        let dir = std::env::temp_dir().join("vanta_image_interp_test");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("interp.png");
        let path_str = path.to_string_lossy().replace('\\', "\\\\");
        let source = format!(
            r#"
import image from "image"
var img = image.create(4, 2, 0x112233)
image.set(img, 1, 1, 0xaabbcc)
print(image.get(img, 1, 1))
print(image.size(img).width)
var flipped = image.flip(img, "h")
print(image.get(flipped, 2, 0))
var rotated = image.rotate(img, 90)
print(image.size(rotated).height)
image.save(img, "{path_str}")
var loaded = image.open("{path_str}")
print(image.get(loaded, 1, 1))
"#
        );
        assert_eq!(run(&source), "11189196\n4\n1122867\n4\n11189196\n");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn audio_stdlib_module() {
        // Import must not open an audio device.
        assert_eq!(
            run(
                r#"
import audio from "audio"
print("ok")
"#
            ),
            "ok\n"
        );

        assert!(run_err(
            r#"
import audio from "audio"
audio.beep()
"#
        )
        .contains("audio.beep"));

        assert!(run_err(
            r#"
import audio from "audio"
audio.beep(-1, 0.1)
"#
        )
        .contains("frequency"));

        assert!(run_err(
            r#"
import audio from "audio"
audio.set_volume(2)
"#
        )
        .contains("audio.set_volume"));

        assert!(run_err(
            r#"
import audio from "audio"
audio.play("missing-sound-file.wav")
"#
        )
        .contains("audio.play"));
    }

    #[test]
    fn compress_stdlib_module() {
        let source = r#"
import compress from "compress"
var text = "hello hello hello hello hello hello hello hello hello hello hello hello"
print(compress.gunzip(compress.gzip(text)))
print(compress.unzlib(compress.zlib(text)))
print(compress.ratio(text) < 1.0)
print(compress.ratio(""))
print(compress.gunzip(compress.gzip("")))
"#;
        assert_eq!(
            run(source),
            "hello hello hello hello hello hello hello hello hello hello hello hello\nhello hello hello hello hello hello hello hello hello hello hello hello\nTrue\n0.0\n\n"
        );

        assert!(run_err(
            r#"
import compress from "compress"
compress.gunzip("!!!")
"#
        )
        .contains("Base64"));

        assert!(run_err(
            r#"
import compress from "compress"
import base64 from "base64"
compress.gunzip(base64.encode("not-gzip"))
"#
        )
        .contains("compress.gunzip"));

        assert!(run_err(
            r#"
import compress from "compress"
compress.gzip(1)
"#
        )
        .contains("compress.gzip"));
    }

    #[test]
    fn json_stdlib_module() {
        let source = r#"
import json from "json"
var payload = json.parse("{\"name\": \"Ada\", \"n\": 1, \"ok\": true, \"xs\": [1, 2]}")
print(payload.name)
print(payload.n)
print(json.is_object(payload))
print(json.is_array(payload.xs))
print(json.is_number(payload.n))
print(json.is_bool(payload.ok))
print(json.is_string(payload.name))
print(json.is_null(json.get(payload, "missing")))
print(json.keys(payload))
print(json.has(payload, "name"))
print(json.get(payload, "missing", "fallback"))
var updated = json.set(payload, "n", 9)
print(updated.n)
print(json.stringify({a: 1, b: [True, null]}))
print(json.valid("{"))
print(json.valid("[]"))
var cloned = json.clone(payload)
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

    #[test]
    fn destructure_var_for_and_match() {
        let source = r#"
var (x, y) = (10, 20)
print(x, y)
const [a, b] = [1, 2]
print(a, b)
var person = { name: "Ada", age: 36 }
var { name, age } = person
print(name, age)
var { name: n } = person
print(n)
var nested = { point: (3, 4) }
var { point: (px, py) } = nested
print(px, py)
for (u, v) in [(1, 2), (3, 4)] {
  print(u, v)
}
match person {
  case { name: "Ada", age: ?years } { print("ok", years) }
  default { print("no") }
}
match person {
  case { name, age } { print(name, age) }
  default { print("no") }
}
"#;
        assert_eq!(
            run(source),
            "10 20\n1 2\nAda 36\nAda\n3 4\n1 2\n3 4\nok 36\nAda 36\n"
        );
    }

    #[test]
    fn destructure_error_cases() {
        assert!(run_err(
            r#"
var (x, y) = (1,)
"#
        )
        .contains("expects 2 value"));
        assert!(run_err(
            r#"
var { name } = (1, 2)
"#
        )
        .contains("as an object pattern"));
        assert!(run_err(
            r#"
var { missing } = { name: "Ada" }
"#
        )
        .contains("object has no field"));
    }

    #[test]
    fn array_fp_methods() {
        let source = r#"
var xs = [1, 2, 3, 4]
print(xs.map((x) => x * 2))
print(xs.filter((x) => x % 2 == 0))
print(xs.reduce((acc, x) => acc + x, 0))
print(xs.find((x) => x > 2))
print(xs.find((x) => x > 9))
print(xs.any((x) => x == 3))
print(xs.all((x) => x > 0))
print([].any((x) => True))
print([].all((x) => False))
func double(x) { return x * 2 }
print(xs.map(double))
"#;
        assert_eq!(
            run(source),
            "[2, 4, 6, 8]\n[2, 4]\n10\n3\nnull\nTrue\nTrue\nFalse\nTrue\n[2, 4, 6, 8]\n"
        );
    }

    #[test]
    fn array_fp_error_cases() {
        assert!(run_err(r#"print([1].map(1))"#).contains("expected function"));
        assert!(run_err(r#"print([1].map())"#).contains("expected 1 argument"));
        assert!(run_err(r#"print([1].filter((x) => x))"#).contains("must return `bool`"));
        assert!(run_err(r#"print([1].reduce((a, x) => a + x))"#).contains("expected 2 argument"));
        assert!(run_err(r#"print([1].find(True))"#).contains("expected function"));
        assert!(run_err(r#"print([1].any((x) => 1))"#).contains("must return `bool`"));
        assert!(run_err(r#"print([1].all((x) => 1))"#).contains("must return `bool`"));
    }

    #[test]
    fn closures_capture_params_and_mutate() {
        let source = r#"
func make_adder(n) {
  return (x) => x + n
}
var add5 = make_adder(5)
print(add5(3))

func make_counter() {
  var n = 0
  return () => {
    n += 1
    return n
  }
}
var c1 = make_counter()
var c2 = make_counter()
print(c1())
print(c1())
print(c2())
print(c1())
"#;
        assert_eq!(run(source), "8\n1\n2\n1\n3\n");
    }

    #[test]
    fn closures_share_and_shadow() {
        let source = r#"
func make_pair() {
  var n = 0
  var inc = () => {
    n += 1
    return n
  }
  var get = () => n
  return [inc, get]
}
var pair = make_pair()
var inc = pair[0]
var get = pair[1]
print(get())
print(inc())
print(get())

func shadow(n) {
  return (n) => n * 2
}
print(shadow(10)(3))
"#;
        assert_eq!(run(source), "0\n1\n1\n6\n");
    }

    #[test]
    fn closures_nested_and_const() {
        let source = r#"
func outer(a) {
  func mid(b) {
    return (c) => a + b + c
  }
  return mid(10)
}
print(outer(1)(100))
"#;
        assert_eq!(run(source), "111\n");

        assert!(run_err(
            r#"
func make() {
  const n = 1
  return () => {
    n = 2
    return n
  }
}
var f = make()
f()
"#
        )
        .contains("cannot assign to const"));
    }

    #[test]
    fn async_await_all_race_and_sleep() {
        let source = r#"
import time from "time"

async func delayed(n) {
  await time.sleep_async(0.02)
  return n
}

print(await delayed(7))
print(await 42)

var a = time.sleep_async(0.05)
var b = time.sleep_async(0.05)
var t0 = time.monotonic()
await all([a, b])
var parallel = time.monotonic() - t0

var t1 = time.monotonic()
await time.sleep_async(0.05)
await time.sleep_async(0.05)
var sequential = time.monotonic() - t1
print(parallel < sequential)

var c = time.sleep_async(0.2)
var d = delayed(9)
print(await race([d, c]))
"#;
        let out = run(source);
        assert!(out.starts_with("7\n42\nTrue\n9\n"), "unexpected output: {out:?}");
    }

    #[test]
    fn async_func_returns_promise() {
        let source = r#"
async func hi() {
  return "ok"
}
var p = hi()
print(type(p))
print(await p)
"#;
        assert_eq!(run(source), "promise\nok\n");
    }

    #[test]
    fn closures_this_and_array_fp() {
        let source = r#"
blueprint Counter {
  public var n: int = 0
  public func constructor(this) {}
  public func make_inc(this) {
    return () => {
      this.n += 1
      return this.n
    }
  }
  public func run_inc(this) {
    var inc = () => {
      this.n += 1
      return this.n
    }
    print(inc())
    print(inc())
  }
}
var c = Counter()
var inc = c.make_inc()
print(inc())
print(inc())
# deferred lambda keeps its own `this` copy (objects are by-value)
print(c.n)

var d = Counter()
d.run_inc()
# mutations during the method are written back with `this`
print(d.n)

var factor = 10
print([1, 2, 3].map((x) => x * factor))
print([1, 2, 3, 4].filter((x) => x > factor / 5))
"#;
        assert_eq!(run(source), "1\n2\n0\n1\n2\n2\n[10, 20, 30]\n[3, 4]\n");
    }

    #[test]
    fn map_literal_index_in_and_methods() {
        let source = r#"
var scores: map[string, int] = map {
  "alice": 10,
  "bob": 20
}
print(scores["alice"])
scores["carol"] = 15
print("bob" in scores)
print(len(scores))
print(type(scores))
print(scores.get("missing"))
print(scores.get("missing", 0))
print(scores.has("alice"))
scores = scores.set("dave", 1)
print(scores["dave"])
print(scores.keys().join(","))
print(scores.is_empty())
var by_id: map[int, string] = map { 1: "a", 2: "b" }
print(by_id[1])
by_id[3] = "c"
print(3 in by_id)
var empty = map {}
print(type(empty))
print(empty.is_empty())
"#;
        assert_eq!(
            run(source),
            "10\nTrue\n3\nmap[string, int]\nnull\n0\nTrue\n1\nalice,bob,carol,dave\nFalse\na\nTrue\nmap[any, any]\nTrue\n"
        );

        let loop_source = r#"
var m: map[string, int] = map { "b": 2, "a": 1 }
for k, v in m {
  print(k, v)
}
for k in m {
  print(k)
}
"#;
        assert_eq!(run(loop_source), "a 1\nb 2\na\nb\n");
    }

    #[test]
    fn map_error_cases() {
        assert!(run_err(
            r#"
var m = map { "a": 1 }
print(m["missing"])
"#
        )
        .contains("map has no key"));
        assert!(run_err(
            r#"
var m = map { "a": 1, 2: 3 }
"#
        )
        .contains("map key type mismatch"));
        assert!(run_err(
            r#"
var m: map[string, int] = map { "a": "x" }
"#
        )
        .contains("type mismatch"));
        assert!(run_err(
            r#"
var m = map { "a": 1 }
print(m.foo())
"#
        )
        .contains("not a method on `map`"));
        assert!(run_err(
            r#"
var m = map { "a": 1 }
m = m.remove("missing")
"#
        )
        .contains("map has no key"));
        assert!(run_err(
            r#"
var m: map[float, int] = map {}
"#
        )
        .contains("map key type must be"));
    }

    #[test]
    fn union_type_accepts_matching_arms() {
        let source = r#"
type Id = string | number | null
var a: Id = "hi"
var b: Id = 3
var c: Id = null
print(a)
print(b)
print(c)
"#;
        assert_eq!(run(source), "hi\n3\nnull\n");
        assert!(run_err(
            r#"
type Id = string | int
var x: Id = True
"#
        )
        .contains("type mismatch"));
    }

    #[test]
    fn type_alias_cycle_errors() {
        assert!(run_err(
            r#"
type A = A
"#
        )
        .contains("cyclic type alias"));
    }

    #[test]
    fn void_return_ok_and_value_fails() {
        assert_eq!(
            run(
                r#"
func noop() -> void {
  return
}
print(noop())
"#
            ),
            "null\n"
        );
        assert!(run_err(
            r#"
func bad() -> void {
  return 1
}
bad()
"#
        )
        .contains("return type mismatch"));
    }

    #[test]
    fn unknown_requires_any_escape() {
        let source = r#"
var u: unknown = 10
print(type(u))
var a: any = u
print(a + 1)
"#;
        assert_eq!(run(source), "int\n11\n");
        assert!(run_err(
            r#"
var u: unknown = 10
var n: int = u
"#
        )
        .contains("got `unknown`"));
        assert!(run_err(
            r#"
var u: unknown = 10
print(u + 1)
"#
        )
        .contains("cannot use value of type `unknown`"));
    }

    #[test]
    fn typed_reassign_rechecks_annotation() {
        assert!(run_err(
            r#"
var x: int = 1
x = "nope"
"#
        )
        .contains("type mismatch"));
        assert_eq!(
            run(
                r#"
var x: unknown = 1
x = "ok"
print(type(x))
"#
            ),
            "string\n"
        );
    }

    #[test]
    fn blueprint_magic_str_and_repr() {
        assert_eq!(
            run(
                r#"
blueprint A {
  public var n: int = 0
  public func constructor(this, n: int) { this.n = n }
  public func __str__(this) -> string { return "A(" + str(this.n) + ")" }
}
print(A(3))
print(str(A(7)))
"#
            ),
            "A(3)\nA(7)\n"
        );
        assert_eq!(
            run(
                r#"
blueprint B {
  public var n: int = 0
  public func constructor(this, n: int) { this.n = n }
  public func __repr__(this) -> string { return "B{" + str(this.n) + "}" }
}
print(B(1))
"#
            ),
            "B{1}\n"
        );
    }

    #[test]
    fn blueprint_magic_eq_and_ne() {
        assert_eq!(
            run(
                r#"
blueprint Point {
  public var x: int = 0
  public func constructor(this, x: int) { this.x = x }
  public func __eq__(this, other) -> bool { return this.x == other.x }
}
var a = Point(5)
var b = Point(5)
var c = Point(9)
print(a == b)
print(a != c)
print(a == c)
"#
            ),
            "True\nTrue\nFalse\n"
        );
    }

    #[test]
    fn blueprint_magic_add_and_lt() {
        assert_eq!(
            run(
                r#"
blueprint N {
  public var v: int = 0
  public func constructor(this, v: int) { this.v = v }
  public func __str__(this) -> string { return str(this.v) }
  public func __add__(this, other) { return N(this.v + other.v) }
  public func __lt__(this, other) -> bool { return this.v < other.v }
}
var a = N(2)
var b = N(5)
print(a + b)
print(a < b)
print(b < a)
"#
            ),
            "7\nTrue\nFalse\n"
        );
    }

    #[test]
    fn blueprint_magic_len_contains_call() {
        assert_eq!(
            run(
                r#"
blueprint Bag {
  public var items: any[] = []
  public func constructor(this, items: any[]) { this.items = items }
  public func __len__(this) -> int { return len(this.items) }
  public func __contains__(this, item) -> bool { return this.items.contains(item) }
  public func __call__(this, item) {
    this.items = this.items.append(item)
    return len(this.items)
  }
}
var b = Bag([1, 2])
print(len(b))
print(2 in b)
print(9 in b)
print(b(3))
print(len(b))
print(3 in b)
"#
            ),
            "2\nTrue\nFalse\n3\n3\nTrue\n"
        );
    }

    #[test]
    fn blueprint_magic_in_requires_contains() {
        assert!(run_err(
            r#"
blueprint Empty {
  public func constructor(this) {}
}
print(1 in Empty())
"#
        )
        .contains("__contains__"));
    }

    #[test]
    fn blueprint_magic_private_ignored() {
        assert_eq!(
            run(
                r#"
blueprint Hidden {
  public var n: int = 0
  public func constructor(this, n: int) { this.n = n }
  private func __str__(this) -> string { return "hidden" }
}
print(Hidden(1))
"#
            ),
            "{n: 1}\n"
        );
    }
}
