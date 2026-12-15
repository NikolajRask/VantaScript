use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VantaError {
    pub message: String,
    pub line: usize,
    pub column: usize,
}

impl VantaError {
    pub fn new(message: impl Into<String>, line: usize, column: usize) -> Self {
        Self {
            message: message.into(),
            line,
            column,
        }
    }
}

impl fmt::Display for VantaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "error at {}:{}: {}",
            self.line, self.column, self.message
        )
    }
}

impl std::error::Error for VantaError {}

pub type Result<T> = std::result::Result<T, VantaError>;
