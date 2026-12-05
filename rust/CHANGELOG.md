# Rust SDK changelog

## 0.1.1

- Package the shared A2A Explorer HTML and conformance fixtures in the Rust crate. The packaged SDK can now build with the `a2a` feature.
- Reject a crate missing the Explorer asset during packaging, including when Cargo verifies only the default features.
- Verify that the crate contains the exact shared conformance files before recording a release artifact.

## 0.1.0

- Combine Toolkit, MCP, A2A, and CLI in `apcore-surfaces` with Core `0.34.1`. Use Cargo features to enable the adapters and their existing command names.
- Support MCP 2026-07-28 with `rmcp 3.12.1` alongside legacy negotiation. Add opt-in multi-round input for published tools and resources.
- Use `a2a-lf 0.4.3` for A2A 1.0 types, and support task streaming, subscriptions, and opt-in webhook delivery.
- Use the shared A2A Explorer for legacy and nested task stream updates. Keep bearer tokens in memory and use a placeholder when copying curl commands.
