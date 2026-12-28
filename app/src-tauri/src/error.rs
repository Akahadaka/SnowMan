//! Errors are shown to the user as they are, so every one is a plain sentence.

pub type Result<T> = std::result::Result<T, String>;

pub trait Context<T> {
    /// Prefixes a technical error with what the app was trying to do.
    fn context<S: Into<String>>(self, what: impl FnOnce() -> S) -> Result<T>;
}

impl<T, E: std::fmt::Display> Context<T> for std::result::Result<T, E> {
    fn context<S: Into<String>>(self, what: impl FnOnce() -> S) -> Result<T> {
        self.map_err(|e| format!("{}: {e}", what().into()))
    }
}
