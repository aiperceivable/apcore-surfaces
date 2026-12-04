pub(crate) mod delegation;
#[cfg(any(feature = "mcp", all(feature = "a2a", feature = "openapi")))]
pub(crate) mod openapi_registration;
