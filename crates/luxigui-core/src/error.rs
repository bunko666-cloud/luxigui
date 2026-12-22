use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LxgError {
    pub message: String,
}

impl LxgError {
    pub fn new(msg: impl Into<String>) -> Self {
        Self {
            message: msg.into(),
        }
    }
}

impl fmt::Display for LxgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for LxgError {}

pub type LxgResult<T> = Result<T, LxgError>;
