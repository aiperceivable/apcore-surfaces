//! Toolkit and protocol adapters for the [APCore runtime](https://crates.io/crates/apcore).
//!
//! Toolkit is always available. Select `mcp`, `a2a`, or `cli` to use the
//! corresponding integration, or `all` to enable the complete feature set.

// Share a tracing callsite per module and level for message-only diagnostics.
// Events with structured fields keep their original callsites.
macro_rules! surface_message_loggers {
    ($($writer:ident => $level:ident),+ $(,)?) => {
        $(
            fn $writer(message: std::fmt::Arguments<'_>) {
                ::tracing::$level!("{message}");
            }
        )+
    };
}

#[cfg(feature = "a2a")]
pub mod a2a;
#[cfg(feature = "cli")]
pub mod cli;
#[cfg(any(feature = "mcp", feature = "a2a"))]
mod internal;
#[cfg(feature = "mcp")]
pub mod mcp;
pub mod toolkit;

#[cfg(all(test, feature = "mcp", feature = "cli"))]
#[path = "../tests/schema_retrieval.rs"]
mod schema_retrieval_tests;
