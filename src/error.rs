use std::fmt;

/// Error unificado de Wrench.
#[derive(Debug)]
pub enum WrenchError {
    Message(String),
    Io(std::io::Error),
    Json(serde_json::Error),
    Http(String),
    NotFound(String),
    Unstable(String),
    Unsupported(String),
}

impl WrenchError {
    pub fn msg(message: impl Into<String>) -> Self {
        WrenchError::Message(message.into())
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        WrenchError::NotFound(message.into())
    }

    pub fn unstable(message: impl Into<String>) -> Self {
        WrenchError::Unstable(message.into())
    }

    pub fn unsupported(message: impl Into<String>) -> Self {
        WrenchError::Unsupported(message.into())
    }
}

impl fmt::Display for WrenchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            WrenchError::Message(m) => write!(f, "{m}"),
            WrenchError::Io(e) => write!(f, "Error de E/S: {e}"),
            WrenchError::Json(e) => write!(f, "Error de JSON: {e}"),
            WrenchError::Http(m) => write!(f, "{m}"),
            WrenchError::NotFound(m) => write!(f, "No encontrado: {m}"),
            WrenchError::Unstable(m) => write!(f, "Canal no estable: {m}"),
            WrenchError::Unsupported(m) => write!(f, "No soportado: {m}"),
        }
    }
}

impl std::error::Error for WrenchError {}

impl From<std::io::Error> for WrenchError {
    fn from(e: std::io::Error) -> Self {
        WrenchError::Io(e)
    }
}

impl From<serde_json::Error> for WrenchError {
    fn from(e: serde_json::Error) -> Self {
        WrenchError::Json(e)
    }
}

pub type Result<T> = std::result::Result<T, WrenchError>;
