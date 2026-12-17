//! Native `rest` stdlib module — Express-style HTTP server.
//!
//! Import with:
//! ```vnt
//! import rest from "rest"
//! var app = rest.create()
//! rest.get(app, "/hello", (req) => { return { status: 200, body: "hi" } })
//! rest.listen(app, 8080)
//! ```

use crate::error::{Result, VantaError};
use crate::interpreter::{FunctionObject, Interpreter, PromiseState, Value};
use crate::stdlib_json;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::rc::Rc;
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

pub const REST_MODULE_KEY: &str = "vanta:stdlib:rest";

pub const REST_EXPORTS: &[&str] = &[
    "create", "get", "post", "put", "patch", "delete", "listen",
];

pub fn rest_export_set() -> HashSet<String> {
    REST_EXPORTS.iter().map(|s| (*s).to_string()).collect()
}

pub fn is_rest_function(name: &str) -> bool {
    REST_EXPORTS.contains(&name)
}

pub fn call_rest(name: &str, values: &[Value]) -> Result<Value> {
    match name {
        "create" => rest_create(values),
        "get" => rest_route("GET", values),
        "post" => rest_route("POST", values),
        "put" => rest_route("PUT", values),
        "patch" => rest_route("PATCH", values),
        "delete" => rest_route("DELETE", values),
        "listen" => Err(VantaError::new(
            "`rest.listen` must be called through the interpreter",
            1,
            1,
        )),
        other => Err(VantaError::new(
            format!("`{other}` is not exported by module `rest`"),
            1,
            1,
        )),
    }
}

pub fn listen<W: Write>(interp: &mut Interpreter<W>, values: &[Value]) -> Result<Value> {
    serve(interp, values, None)
}

struct PendingResponse {
    request: Request,
    promise: Rc<RefCell<PromiseState>>,
}

struct RestLoopState {
    server: Server,
    app_id: i64,
    pending: Vec<PendingResponse>,
    /// Completed responses counted toward `max_requests`.
    completed: usize,
    max_requests: Option<usize>,
}

thread_local! {
    static ACTIVE_LOOP: RefCell<Option<Rc<RefCell<RestLoopState>>>> = const { RefCell::new(None) };
}

/// Called from `await` while a handler is blocked on I/O — keeps accepting/polling.
pub fn await_tick<W: Write>(interp: &mut Interpreter<W>) -> Result<()> {
    let shared = ACTIVE_LOOP.with(|slot| slot.borrow().clone());
    let Some(shared) = shared else {
        return Ok(());
    };
    tick_once(interp, &shared)
}

fn serve<W: Write>(
    interp: &mut Interpreter<W>,
    values: &[Value],
    max_requests: Option<usize>,
) -> Result<Value> {
    expect_arity("rest.listen", values, 2, 3)?;
    let app_id = as_app_id("rest.listen", &values[0])?;
    let port = as_port("rest.listen", &values[1])?;
    let host = if values.len() == 3 {
        as_string("rest.listen", &values[2])?.to_string()
    } else {
        "127.0.0.1".to_string()
    };

    ensure_app(app_id)?;

    let addr = format!("{host}:{port}");
    let server = Server::http(&addr).map_err(|err| {
        VantaError::new(
            format!("`rest.listen` could not bind `{addr}`: {err}"),
            1,
            1,
        )
    })?;

    let shared = Rc::new(RefCell::new(RestLoopState {
        server,
        app_id,
        pending: Vec::new(),
        completed: 0,
        max_requests,
    }));

    ACTIVE_LOOP.with(|slot| {
        *slot.borrow_mut() = Some(Rc::clone(&shared));
    });

    let result = (|| {
        loop {
            tick_once(interp, &shared)?;
            let state = shared.borrow();
            if let Some(max) = state.max_requests {
                if state.completed >= max {
                    break;
                }
            }
            drop(state);
            // Idle briefly so await_tick / clients can progress without busy-spinning.
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(Value::Null)
    })();

    ACTIVE_LOOP.with(|slot| {
        *slot.borrow_mut() = None;
    });

    result
}

fn tick_once<W: Write>(
    interp: &mut Interpreter<W>,
    shared: &Rc<RefCell<RestLoopState>>,
) -> Result<()> {
    poll_pending(interp, shared)?;

    // Accept without blocking forever so pending I/O keeps moving.
    let next = {
        let state = shared.borrow();
        if let Some(max) = state.max_requests {
            if state.completed >= max {
                return Ok(());
            }
        }
        state
            .server
            .recv_timeout(Duration::from_millis(5))
            .unwrap_or(None)
    };

    if let Some(request) = next {
        start_request(interp, shared, request)?;
    }
    Ok(())
}

fn poll_pending<W: Write>(
    interp: &mut Interpreter<W>,
    shared: &Rc<RefCell<RestLoopState>>,
) -> Result<()> {
    let mut still = Vec::new();
    let pending = std::mem::take(&mut shared.borrow_mut().pending);
    for PendingResponse { request, promise } in pending {
        match Interpreter::<W>::try_settle_promise_cell(&promise) {
            None => still.push(PendingResponse { request, promise }),
            Some(Ok(value)) => {
                finish_response(shared, request, value);
            }
            Some(Err(msg)) => {
                finish_raw(shared, request, error_response(500, &msg));
            }
        }
    }
    shared.borrow_mut().pending.append(&mut still);
    let _ = interp; // settle helpers are static; keep signature for future use
    Ok(())
}

fn start_request<W: Write>(
    interp: &mut Interpreter<W>,
    shared: &Rc<RefCell<RestLoopState>>,
    mut request: Request,
) -> Result<()> {
    let app_id = shared.borrow().app_id;
    let method = method_name(request.method());
    let raw_url = request.url().to_string();
    let (path, query) = split_url(&raw_url);

    let mut header_fields = HashMap::new();
    for header in request.headers() {
        let key = header.field.as_str().as_str().to_ascii_lowercase();
        let value = header.value.as_str().to_string();
        header_fields.insert(key, Value::String(value));
    }

    let mut body = String::new();
    let _ = std::io::Read::read_to_string(&mut request.as_reader(), &mut body);

    let mut req_fields = HashMap::new();
    req_fields.insert("method".into(), Value::String(method.clone()));
    req_fields.insert("path".into(), Value::String(path.clone()));
    req_fields.insert("query".into(), Value::String(query));
    req_fields.insert(
        "headers".into(),
        Value::Object {
            fields: header_fields,
            interface_name: None,
            blueprint_name: None,
        },
    );
    req_fields.insert("body".into(), Value::String(body));
    let req_value = Value::Object {
        fields: req_fields,
        interface_name: None,
        blueprint_name: None,
    };

    let Some(handler) = find_handler(app_id, &method, &path) else {
        finish_raw(shared, request, error_response(404, "Not Found"));
        return Ok(());
    };

    let outcome = interp.call_function(&handler, vec![req_value]);

    match outcome {
        Ok(Value::Promise(cell)) => match Interpreter::<W>::try_settle_promise_cell(&cell) {
            Some(Ok(value)) => finish_response(shared, request, value),
            Some(Err(msg)) => finish_raw(shared, request, error_response(500, &msg)),
            None => {
                shared.borrow_mut().pending.push(PendingResponse {
                    request,
                    promise: cell,
                });
            }
        },
        Ok(value) => finish_response(shared, request, value),
        Err(err) => finish_raw(shared, request, error_response(500, &err.message)),
    }
    Ok(())
}

fn finish_response(shared: &Rc<RefCell<RestLoopState>>, request: Request, value: Value) {
    let response = match value_to_http_response(value) {
        Ok(resp) => resp,
        Err(err) => error_response(500, &err.message),
    };
    finish_raw(shared, request, response);
}

fn finish_raw(
    shared: &Rc<RefCell<RestLoopState>>,
    request: Request,
    response: Response<std::io::Cursor<Vec<u8>>>,
) {
    let _ = request.respond(response);
    shared.borrow_mut().completed += 1;
}

// ─── Registry ────────────────────────────────────────────────────────────────

struct Route {
    method: String,
    path: String,
    handler: Rc<FunctionObject>,
}

struct App {
    routes: Vec<Route>,
}

struct RestRegistry {
    next_id: i64,
    apps: HashMap<i64, App>,
}

impl RestRegistry {
    fn new() -> Self {
        Self {
            next_id: 1,
            apps: HashMap::new(),
        }
    }
}

thread_local! {
    static REGISTRY: RefCell<RestRegistry> = RefCell::new(RestRegistry::new());
}

fn with_registry<F, T>(f: F) -> T
where
    F: FnOnce(&mut RestRegistry) -> T,
{
    REGISTRY.with(|reg| f(&mut reg.borrow_mut()))
}

fn app_handle(id: i64) -> Value {
    let mut fields = HashMap::new();
    fields.insert("id".into(), Value::Number(id));
    Value::Object {
        fields,
        interface_name: None,
        blueprint_name: None,
    }
}

fn as_app_id(name: &str, value: &Value) -> Result<i64> {
    match value {
        Value::Object { fields, .. } => match fields.get("id") {
            Some(Value::Number(n)) => Ok(*n),
            Some(other) => Err(VantaError::new(
                format!(
                    "`{name}` app handle field `id` expected int, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            )),
            None => Err(VantaError::new(
                format!("`{name}` expected app handle with `id` field"),
                1,
                1,
            )),
        },
        Value::Number(n) => Ok(*n),
        other => Err(VantaError::new(
            format!(
                "`{name}` expected app handle object, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn ensure_app(id: i64) -> Result<()> {
    with_registry(|reg| {
        if reg.apps.contains_key(&id) {
            Ok(())
        } else {
            Err(VantaError::new(
                format!("`rest`: unknown app id `{id}`"),
                1,
                1,
            ))
        }
    })
}

fn find_handler(app_id: i64, method: &str, path: &str) -> Option<Rc<FunctionObject>> {
    with_registry(|reg| {
        let app = reg.apps.get(&app_id)?;
        app.routes
            .iter()
            .find(|r| r.method == method && r.path == path)
            .map(|r| Rc::clone(&r.handler))
    })
}

// ─── create / routes ─────────────────────────────────────────────────────────

fn rest_create(values: &[Value]) -> Result<Value> {
    expect_arity("rest.create", values, 0, 0)?;
    with_registry(|reg| {
        let id = reg.next_id;
        reg.next_id += 1;
        reg.apps.insert(id, App { routes: Vec::new() });
        Ok(app_handle(id))
    })
}

fn rest_route(method: &str, values: &[Value]) -> Result<Value> {
    let name = format!("rest.{}", method.to_lowercase());
    expect_arity(&name, values, 3, 3)?;
    let app_id = as_app_id(&name, &values[0])?;
    let path = as_string(&name, &values[1])?.to_string();
    if !path.starts_with('/') {
        return Err(VantaError::new(
            format!("`{name}` path must start with `/`"),
            1,
            1,
        ));
    }
    let handler = match &values[2] {
        Value::Function(f) => Rc::clone(f),
        other => {
            return Err(VantaError::new(
                format!(
                    "`{name}` expected function handler, got `{}`",
                    other.type_name()
                ),
                1,
                1,
            ));
        }
    };

    with_registry(|reg| {
        let Some(app) = reg.apps.get_mut(&app_id) else {
            return Err(VantaError::new(
                format!("`rest`: unknown app id `{app_id}`"),
                1,
                1,
            ));
        };
        app.routes.push(Route {
            method: method.to_string(),
            path,
            handler,
        });
        Ok(Value::Null)
    })
}

// ─── HTTP helpers ────────────────────────────────────────────────────────────

fn method_name(method: &Method) -> String {
    match *method {
        Method::Get => "GET".into(),
        Method::Post => "POST".into(),
        Method::Put => "PUT".into(),
        Method::Delete => "DELETE".into(),
        Method::Patch => "PATCH".into(),
        Method::Head => "HEAD".into(),
        Method::Options => "OPTIONS".into(),
        Method::Trace => "TRACE".into(),
        Method::Connect => "CONNECT".into(),
        Method::NonStandard(ref s) => s.as_str().to_ascii_uppercase(),
    }
}

fn split_url(url: &str) -> (String, String) {
    match url.split_once('?') {
        Some((path, query)) => (path.to_string(), query.to_string()),
        None => (url.to_string(), String::new()),
    }
}

fn value_to_http_response(value: Value) -> Result<Response<std::io::Cursor<Vec<u8>>>> {
    match value {
        Value::Null => Ok(Response::from_data(Vec::new()).with_status_code(StatusCode(204))),
        Value::String(body) => {
            let mut response = Response::from_string(body).with_status_code(StatusCode(200));
            if let Ok(header) = Header::from_bytes(b"Content-Type", b"text/plain; charset=utf-8") {
                response = response.with_header(header);
            }
            Ok(response)
        }
        Value::Object { fields, .. } => {
            let status = match fields.get("status") {
                Some(Value::Number(n)) if (100..=599).contains(n) => *n as u16,
                Some(Value::Number(_)) => {
                    return Err(VantaError::new(
                        "response `status` must be an HTTP status code (100–599)",
                        1,
                        1,
                    ));
                }
                Some(other) => {
                    return Err(VantaError::new(
                        format!(
                            "response `status` expected int, got `{}`",
                            other.type_name()
                        ),
                        1,
                        1,
                    ));
                }
                None => 200,
            };

            let mut header_map: HashMap<String, String> = HashMap::new();
            if let Some(headers) = fields.get("headers") {
                let hdrs = as_object("response.headers", headers)?;
                for (k, v) in hdrs {
                    let value = match v {
                        Value::String(s) => s.clone(),
                        other => {
                            return Err(VantaError::new(
                                format!(
                                    "response header `{k}` expected string, got `{}`",
                                    other.type_name()
                                ),
                                1,
                                1,
                            ));
                        }
                    };
                    header_map.insert(k.to_ascii_lowercase(), value);
                }
            }

            let (body_bytes, default_ct) = match fields.get("body") {
                None | Some(Value::Null) => (Vec::new(), None),
                Some(Value::String(s)) => (s.as_bytes().to_vec(), Some("text/plain; charset=utf-8")),
                Some(Value::Object { .. } | Value::Array(_) | Value::Tuple(_)) => {
                    let json = stdlib_json::to_json(fields.get("body").unwrap())?;
                    let text = if json.is_object() || json.is_array() {
                        serde_json::to_string(&json).map_err(|err| {
                            VantaError::new(
                                format!("could not encode response body as JSON: {err}"),
                                1,
                                1,
                            )
                        })?
                    } else {
                        json.to_string()
                    };
                    (
                        text.into_bytes(),
                        Some("application/json; charset=utf-8"),
                    )
                }
                Some(other) => {
                    return Err(VantaError::new(
                        format!(
                            "response `body` expected string, object, array, or null, got `{}`",
                            other.type_name()
                        ),
                        1,
                        1,
                    ));
                }
            };

            if !header_map.contains_key("content-type") {
                if let Some(ct) = default_ct {
                    header_map.insert("content-type".into(), ct.into());
                }
            }

            let mut response =
                Response::from_data(body_bytes).with_status_code(StatusCode(status));
            for (k, v) in header_map {
                if let Ok(header) = Header::from_bytes(k.as_bytes(), v.as_bytes()) {
                    response = response.with_header(header);
                }
            }
            Ok(response)
        }
        other => Err(VantaError::new(
            format!(
                "handler must return string, object, or null, got `{}`",
                other.type_name()
            ),
            1,
            1,
        )),
    }
}

fn error_response(status: u16, message: &str) -> Response<std::io::Cursor<Vec<u8>>> {
    let mut response = Response::from_string(message.to_string()).with_status_code(StatusCode(status));
    if let Ok(header) = Header::from_bytes(b"Content-Type", b"text/plain; charset=utf-8") {
        response = response.with_header(header);
    }
    response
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

fn as_string<'a>(name: &str, value: &'a Value) -> Result<&'a str> {
    match value {
        Value::String(s) => Ok(s),
        other => Err(VantaError::new(
            format!("`{name}` expected string, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn as_object<'a>(name: &str, value: &'a Value) -> Result<&'a HashMap<String, Value>> {
    match value {
        Value::Object { fields, .. } => Ok(fields),
        other => Err(VantaError::new(
            format!("`{name}` expected object, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

fn as_port(name: &str, value: &Value) -> Result<u16> {
    match value {
        Value::Number(n) if (1..=65535).contains(n) => Ok(*n as u16),
        Value::Number(_) => Err(VantaError::new(
            format!("`{name}` port must be an int from 1 to 65535"),
            1,
            1,
        )),
        other => Err(VantaError::new(
            format!("`{name}` expected int port, got `{}`", other.type_name()),
            1,
            1,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ast::{Param, Stmt};
    use crate::interpreter::Interpreter;
    use std::io::Cursor;
    use std::net::TcpListener;
    use std::sync::{Arc, Barrier};
    use std::thread;
    use std::time::Duration;

    fn empty_handler() -> Rc<FunctionObject> {
        Rc::new(FunctionObject::plain(
            "handler".into(),
            vec![Param {
                name: "req".into(),
                type_annotation: None,
                optional: false,
                variadic: false,
                default: None,
            }],
            None,
            vec![Stmt::Return {
                value: Some(crate::ast::Expr::Object {
                    fields: vec![
                        crate::ast::ObjectField::Field(
                            "status".into(),
                            crate::ast::Expr::Number(200),
                        ),
                        crate::ast::ObjectField::Field(
                            "body".into(),
                            crate::ast::Expr::String("ok".into()),
                        ),
                    ],
                }),
                span: crate::ast::Span::at(1, 1),
            }],
        ))
    }

    #[test]
    fn create_and_route_registers_handler() {
        let app = rest_create(&[]).unwrap();
        let id = as_app_id("test", &app).unwrap();
        rest_route(
            "GET",
            &[
                app,
                Value::String("/hi".into()),
                Value::Function(empty_handler()),
            ],
        )
        .unwrap();
        assert!(find_handler(id, "GET", "/hi").is_some());
        assert!(find_handler(id, "POST", "/hi").is_none());
    }

    #[test]
    fn serve_one_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        let app = rest_create(&[]).unwrap();
        rest_route(
            "GET",
            &[
                app.clone(),
                Value::String("/hi".into()),
                Value::Function(empty_handler()),
            ],
        )
        .unwrap();

        let barrier = Arc::new(Barrier::new(2));
        let barrier_client = Arc::clone(&barrier);
        let client = thread::spawn(move || {
            barrier_client.wait();
            thread::sleep(Duration::from_millis(50));
            ureq::get(&format!("http://127.0.0.1:{port}/hi"))
                .timeout(Duration::from_secs(2))
                .call()
                .unwrap()
                .into_string()
                .unwrap()
        });

        let mut interp = Interpreter::with_writer(Cursor::new(Vec::new()));
        barrier.wait();
        serve(
            &mut interp,
            &[app, Value::Number(port as i64)],
            Some(1),
        )
        .unwrap();

        let body = client.join().unwrap();
        assert_eq!(body, "ok");
    }

    #[test]
    fn serve_concurrent_async_handlers() {
        use crate::lexer::Lexer;
        use crate::parser::Parser;

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        drop(listener);

        // `deep` tracks nested in-flight handlers; overlap is set if a second
        // handler starts while the first is still awaiting.
        let source = r#"
import rest from "rest"
import time from "time"

var app = rest.create()
var deep = 0
var overlapped = False

rest.get(app, "/slow", async (req) => {
  deep = deep + 1
  if deep > 1 {
    overlapped = True
  }
  await time.sleep_async(0.15)
  deep = deep - 1
  if overlapped {
    return "overlap"
  }
  return "solo"
})
"#;
        let mut interp = Interpreter::with_writer(Cursor::new(Vec::new()));
        let tokens = Lexer::new(source).tokenize().unwrap();
        let program = Parser::new(tokens).parse().unwrap();
        interp.interpret(&program).unwrap();

        let app = interp.test_global("app").expect("app binding");

        let barrier = Arc::new(Barrier::new(3));
        let mut clients = Vec::new();
        for delay_ms in [40_u64, 70] {
            let barrier_client = Arc::clone(&barrier);
            clients.push(thread::spawn(move || {
                barrier_client.wait();
                thread::sleep(Duration::from_millis(delay_ms));
                ureq::get(&format!("http://127.0.0.1:{port}/slow"))
                    .timeout(Duration::from_secs(3))
                    .call()
                    .unwrap()
                    .into_string()
                    .unwrap()
            }));
        }

        barrier.wait();
        serve(
            &mut interp,
            &[app, Value::Number(port as i64)],
            Some(2),
        )
        .unwrap();

        let bodies: Vec<String> = clients
            .into_iter()
            .map(|c| c.join().unwrap())
            .collect();
        assert!(
            bodies.iter().any(|b| b == "overlap"),
            "expected overlapping handlers, bodies={bodies:?}, overlapped={:?}",
            interp.test_global("overlapped")
        );
    }
}
