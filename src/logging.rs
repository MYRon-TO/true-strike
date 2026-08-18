//! Process-wide tracing initialization.

/// Installs the process-wide tracing subscriber.
///
/// This entry point may initialize tracing only once. A repeated call returns
/// the subscriber installation error instead of silently replacing it.
pub fn init() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    tracing_subscriber::fmt().try_init()
}
