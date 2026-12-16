use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::process;
use vanta::{check_source, Diagnostic, Severity};

fn main() {
    let mut args = env::args().skip(1);
    let Some(first) = args.next() else {
        print_usage();
        process::exit(1);
    };

    match first.as_str() {
        "help" | "-h" | "--help" => print_usage(),
        "run" => {
            let Some(path) = args.next() else {
                eprintln!("error: missing path to .vnt file");
                print_usage();
                process::exit(1);
            };
            let script_args: Vec<String> = args.collect();
            run_file(&path, &script_args);
        }
        "check" => {
            let mut json = false;
            let mut path: Option<String> = None;
            for arg in args {
                match arg.as_str() {
                    "--json" => json = true,
                    other if path.is_none() => path = Some(other.to_string()),
                    other => {
                        eprintln!("error: unexpected argument `{other}`");
                        print_usage();
                        process::exit(1);
                    }
                }
            }
            let Some(path) = path else {
                eprintln!("error: missing path to .vnt file (or `-` for stdin)");
                print_usage();
                process::exit(1);
            };
            check_cmd(&path, json);
        }
        path if looks_like_script(path) => {
            let script_args: Vec<String> = args.collect();
            run_file(path, &script_args);
        }
        other => {
            eprintln!("error: unknown command `{other}`");
            print_usage();
            process::exit(1);
        }
    }
}

fn looks_like_script(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("vnt"))
        || Path::new(path).exists()
}

fn run_file(path: &str, args: &[String]) {
    if let Err(e) = vanta::run_file_with_args(Path::new(path), args) {
        eprintln!("{e}");
        process::exit(1);
    }
}

fn check_cmd(path: &str, json: bool) {
    let (source, display_path) = if path == "-" {
        let mut buf = String::new();
        if let Err(e) = io::stdin().read_to_string(&mut buf) {
            eprintln!("error: could not read stdin: {e}");
            process::exit(1);
        }
        (buf, None)
    } else {
        match fs::read_to_string(path) {
            Ok(s) => (s, Some(Path::new(path))),
            Err(e) => {
                eprintln!("error: could not read `{path}`: {e}");
                process::exit(1);
            }
        }
    };

    let diagnostics = check_source(&source, display_path);
    if json {
        print_json(&diagnostics);
    } else {
        for d in &diagnostics {
            eprintln!("{d}");
        }
    }

    let has_error = diagnostics
        .iter()
        .any(|d| d.severity == Severity::Error);
    if has_error {
        process::exit(1);
    }
}

fn print_json(diagnostics: &[Diagnostic]) {
    let items: Vec<serde_json::Value> = diagnostics
        .iter()
        .map(|d| {
            serde_json::json!({
                "severity": d.severity.as_str(),
                "message": d.message,
                "line": d.span.line,
                "column": d.span.column,
                "endLine": d.span.end_line,
                "endColumn": d.span.end_column,
            })
        })
        .collect();
    println!("{}", serde_json::Value::Array(items));
}

fn print_usage() {
    eprintln!("VantaScript (vantac)\n");
    eprintln!("Usage:");
    eprintln!("  vantac <file.vnt> [args...]       Run a VantaScript program");
    eprintln!("  vantac run <file.vnt> [args...]   Same as above");
    eprintln!("  vantac check <file.vnt>           Report type warnings and parse errors");
    eprintln!("  vantac check --json <file|->      Same, as JSON (stdin when path is `-`)");
    eprintln!("  vantac help                       Show this help");
}
