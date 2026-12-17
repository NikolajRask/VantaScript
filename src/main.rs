use std::env;
use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::process;
use vanta::{check_source, hover_at, Diagnostic, Severity};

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
            let mut from: Option<String> = None;
            let mut path: Option<String> = None;
            let mut args = args;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    "--from" => {
                        let Some(value) = args.next() else {
                            eprintln!("error: `--from` requires a path");
                            process::exit(1);
                        };
                        from = Some(value);
                    }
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
            check_cmd(&path, json, from.as_deref());
        }
        "hover" => {
            let mut json = false;
            let mut line: Option<usize> = None;
            let mut column: Option<usize> = None;
            let mut from: Option<String> = None;
            let mut path: Option<String> = None;
            while let Some(arg) = args.next() {
                match arg.as_str() {
                    "--json" => json = true,
                    "--from" => {
                        let Some(value) = args.next() else {
                            eprintln!("error: `--from` requires a path");
                            process::exit(1);
                        };
                        from = Some(value);
                    }
                    "--line" => {
                        let Some(value) = args.next() else {
                            eprintln!("error: `--line` requires a number");
                            process::exit(1);
                        };
                        line = Some(parse_usize_arg("--line", &value));
                    }
                    "--column" => {
                        let Some(value) = args.next() else {
                            eprintln!("error: `--column` requires a number");
                            process::exit(1);
                        };
                        column = Some(parse_usize_arg("--column", &value));
                    }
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
            let Some(line) = line else {
                eprintln!("error: missing `--line N`");
                print_usage();
                process::exit(1);
            };
            let Some(column) = column else {
                eprintln!("error: missing `--column M`");
                print_usage();
                process::exit(1);
            };
            hover_cmd(&path, line, column, json, from.as_deref());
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

fn parse_usize_arg(flag: &str, value: &str) -> usize {
    match value.parse::<usize>() {
        Ok(n) if n >= 1 => n,
        _ => {
            eprintln!("error: {flag} expects a 1-based positive integer, got `{value}`");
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

fn read_source(path: &str) -> String {
    if path == "-" {
        let mut buf = String::new();
        if let Err(e) = io::stdin().read_to_string(&mut buf) {
            eprintln!("error: could not read stdin: {e}");
            process::exit(1);
        }
        buf
    } else {
        match fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("error: could not read `{path}`: {e}");
                process::exit(1);
            }
        }
    }
}

fn check_cmd(path: &str, json: bool, from: Option<&str>) {
    let source = read_source(path);
    let from_path = from
        .map(Path::new)
        .or_else(|| (path != "-").then_some(Path::new(path)));

    let diagnostics = check_source(&source, from_path);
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

fn hover_cmd(path: &str, line: usize, column: usize, json: bool, from: Option<&str>) {
    let source = read_source(path);
    // Prefer explicit `--from` for import resolution; otherwise use the source file path.
    let from_path = from
        .map(Path::new)
        .or_else(|| (path != "-").then_some(Path::new(path)));
    let info = hover_at(&source, line, column, from_path);
    if json {
        let contents = info.as_ref().map(|h| h.contents.as_str());
        println!("{}", serde_json::json!({ "contents": contents }));
    } else if let Some(info) = info {
        println!("{}", info.contents);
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
    eprintln!("  vantac check [--from <file>] [--json] <file|->");
    eprintln!("                                   Same; `--from` sets import base (for stdin)");
    eprintln!(
        "  vantac hover --line N --column M [--from <file>] [--json] <file|->"
    );
    eprintln!("                                   Hover type info at 1-based position");
    eprintln!("                                   `--from` sets the import base path (for stdin)");
    eprintln!("  vantac help                       Show this help");
}
