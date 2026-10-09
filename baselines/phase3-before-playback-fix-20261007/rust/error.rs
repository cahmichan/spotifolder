use serde::Serialize;
#[derive(Debug, Serialize)]
pub struct AppError {
    pub kind: &'static str,
    pub message: String,
}
impl From<String> for AppError {
    fn from(message: String) -> Self {
        let lower = message.to_lowercase();
        let kind = if lower.contains("rate limit") {
            "rate_limited"
        } else if lower.contains("sign in") || lower.contains("login") || lower.contains("401") {
            "auth"
        } else if lower.contains("premium") {
            "premium_required"
        } else if lower.contains("network") || lower.contains("cannot reach") {
            "network"
        } else if lower.contains("404") {
            "not_found"
        } else {
            "internal"
        };
        Self { kind, message }
    }
}
impl From<&str> for AppError {
    fn from(message: &str) -> Self {
        message.to_string().into()
    }
}
impl std::fmt::Display for AppError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for AppError {}
pub type Result<T> = std::result::Result<T, AppError>;
