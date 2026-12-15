use std::env;
use std::path::Path;
use std::process;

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
            run_file(&path);
        }
        path if looks_like_script(path) => run_file(path),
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

fn run_file(path: &str) {
    if let Err(e) = vanta::run_file(Path::new(path)) {
        eprintln!("{e}");
        process::exit(1);
    }
}

fn print_usage() {
    eprintln!("VantaScript (vantac)\n");
    eprintln!("Usage:");
    eprintln!("  vantac <file.vnt>       Run a VantaScript program");
    eprintln!("  vantac run <file.vnt>   Same as above");
    eprintln!("  vantac help             Show this help");
}
