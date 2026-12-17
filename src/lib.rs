pub mod ast;
pub mod checker;
pub mod error;
pub mod interpreter;
pub mod lexer;
pub mod parser;
pub mod stdlib_array;
pub mod stdlib_audio;
pub mod stdlib_base64;
pub mod stdlib_chess;
pub mod stdlib_color;
pub mod stdlib_compress;
pub mod stdlib_crypto;
pub mod stdlib_csv;
pub mod stdlib_fetch;
pub mod stdlib_fs;
pub mod stdlib_game;
pub mod stdlib_graph;
pub mod stdlib_gui;
pub mod stdlib_hash;
pub mod stdlib_image;
pub mod stdlib_json;
pub mod stdlib_map;
pub mod stdlib_math;
pub mod stdlib_os;
pub mod stdlib_path;
pub mod stdlib_random;
pub mod stdlib_regex;
pub mod stdlib_rest;
pub mod stdlib_sqlite;
pub mod stdlib_stats;
pub mod stdlib_string;
pub mod stdlib_test;
pub mod stdlib_time;
pub mod stdlib_uuid;
pub mod token;

pub use checker::{check_source, hover_at, Diagnostic, HoverInfo, Severity};

use error::{Result, VantaError};
use interpreter::Interpreter;
use lexer::Lexer;
use parser::Parser;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Lex, parse, and interpret a VantaScript source string, writing to stdout.
pub fn run(source: &str) -> Result<()> {
    run_with_path(source, PathBuf::from("<memory>"))
}

/// Lex, parse, and interpret a `.vnt` file from disk.
pub fn run_file(path: &Path) -> Result<()> {
    run_file_with_args(path, &[])
}

/// Like `run_file`, with script argv for `os.args()`.
pub fn run_file_with_args(path: &Path, args: &[String]) -> Result<()> {
    let source = fs::read_to_string(path).map_err(|e| {
        VantaError::new(format!("could not read `{}`: {e}", path.display()), 1, 1)
    })?;
    let path = path
        .canonicalize()
        .unwrap_or_else(|_| path.to_path_buf());
    run_with_path_and_args(&source, path, args)
}

/// Lex, parse, and interpret source into the given writer (useful for tests).
pub fn run_with_writer<W: Write>(source: &str, writer: W) -> Result<()> {
    run_with_writer_and_path(source, PathBuf::from("<memory>"), writer)
}

/// Lex, parse, and interpret source with an explicit file path for import resolution.
pub fn run_with_path(source: &str, path: PathBuf) -> Result<()> {
    run_with_path_and_args(source, path, &[])
}

/// Like `run_with_path`, with script argv for `os.args()`.
pub fn run_with_path_and_args(source: &str, path: PathBuf, args: &[String]) -> Result<()> {
    let tokens = Lexer::new(source).tokenize()?;
    let program = Parser::new(tokens).parse()?;
    let mut interpreter =
        Interpreter::with_writer_path_and_args(std::io::stdout(), path, args.to_vec());
    interpreter.interpret(&program)
}

/// Like `run_with_path`, but writes output to `writer`.
pub fn run_with_writer_and_path<W: Write>(
    source: &str,
    path: PathBuf,
    writer: W,
) -> Result<()> {
    run_with_writer_path_and_args(source, path, writer, &[])
}

/// Like `run_with_writer_and_path`, with script argv for `os.args()`.
pub fn run_with_writer_path_and_args<W: Write>(
    source: &str,
    path: PathBuf,
    writer: W,
    args: &[String],
) -> Result<()> {
    let tokens = Lexer::new(source).tokenize()?;
    let program = Parser::new(tokens).parse()?;
    let mut interpreter = Interpreter::with_writer_path_and_args(writer, path, args.to_vec());
    interpreter.interpret(&program)
}
