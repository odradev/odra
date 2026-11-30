//! Logging utilities with configurable log levels.

use std::sync::OnceLock;

/// Log levels in order of verbosity (from least to most verbose).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum LogLevel {
    None = 0,
    Error = 1,
    Warn = 2,
    Info = 3,
    Debug = 4
}

impl LogLevel {
    fn from_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "none" => LogLevel::None,
            "error" => LogLevel::Error,
            "warn" => LogLevel::Warn,
            "info" => LogLevel::Info,
            "debug" => LogLevel::Debug,
            _ => LogLevel::Info // Default to info
        }
    }
}

static LOG_LEVEL: OnceLock<LogLevel> = OnceLock::new();

/// Initialize log level from environment variable.
/// Should be called once at startup.
pub fn init_log_level() {
    let level_str = std::env::var("ODRA_LOG_LEVEL").unwrap_or_else(|_| "info".to_string());
    LOG_LEVEL.set(LogLevel::from_str(&level_str)).ok();
}

fn get_log_level() -> LogLevel {
    *LOG_LEVEL.get_or_init(|| {
        let level_str = std::env::var("ODRA_LOG_LEVEL").unwrap_or_else(|_| "info".to_string());
        LogLevel::from_str(&level_str)
    })
}

fn should_log(level: LogLevel) -> bool {
    get_log_level() >= level
}

/// Info message.
pub fn info<T: AsRef<str>>(message: T) {
    if should_log(LogLevel::Info) {
        prettycli::info(message.as_ref());
    }
}

/// Debug message.
pub fn debug<T: AsRef<str>>(message: T) {
    if should_log(LogLevel::Debug) {
        // reuse info style for now but strictly filtered by Debug level
        println!("[DEBUG] {}", message.as_ref());
    }
}

/// Warning message.
pub fn warn<T: AsRef<str>>(message: T) {
    if should_log(LogLevel::Warn) {
        prettycli::warn(message.as_ref());
    }
}

/// Error message.
pub fn error<T: AsRef<str>>(message: T) {
    if should_log(LogLevel::Error) {
        prettycli::error(message.as_ref());
    }
}

/// Wait message (treated as info level).
pub fn wait<T: AsRef<str>>(message: T) {
    if should_log(LogLevel::Info) {
        prettycli::wait(message.as_ref());
    }
}

/// Link message (treated as info level).
pub fn link<T: AsRef<str>>(message: T) {
    if should_log(LogLevel::Info) {
        prettycli::link(message.as_ref());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_names_are_parsed_case_insensitively() {
        assert_eq!(LogLevel::from_str("none"), LogLevel::None);
        assert_eq!(LogLevel::from_str("error"), LogLevel::Error);
        assert_eq!(LogLevel::from_str("warn"), LogLevel::Warn);
        assert_eq!(LogLevel::from_str("info"), LogLevel::Info);
        assert_eq!(LogLevel::from_str("debug"), LogLevel::Debug);
        assert_eq!(LogLevel::from_str("DEBUG"), LogLevel::Debug);
        assert_eq!(LogLevel::from_str("Warn"), LogLevel::Warn);
    }

    #[test]
    fn unknown_level_is_info() {
        assert_eq!(LogLevel::from_str("verbose"), LogLevel::Info);
        assert_eq!(LogLevel::from_str(""), LogLevel::Info);
    }

    #[test]
    fn the_configured_level_and_the_less_verbose_ones_are_logged() {
        // The test process sets no ODRA_LOG_LEVEL, so the level is the default one, info.
        assert_eq!(std::env::var("ODRA_LOG_LEVEL").ok(), None);
        assert!(should_log(LogLevel::Error));
        assert!(should_log(LogLevel::Info));
        assert!(!should_log(LogLevel::Debug));
    }
}
