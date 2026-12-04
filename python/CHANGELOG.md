# Python SDK changelog

## 0.1.0

- Combine Toolkit, MCP, A2A, and CLI in `apcore-surfaces` with Core `0.34.1`. Use extras to install the adapters, which retain the `apcore-mcp`, `apcore-a2a`, and `apcore-cli` commands.
- Support MCP 2026-07-28 alongside legacy negotiation with `mcp 2.3.0`. Add opt-in multi-round input for published tools and resources.
- Upgrade to `a2a-sdk 1.4.0`. Add extension advertising and optional enforcement of required extensions.
- Use the shared A2A Explorer for legacy and nested task stream updates. Keep bearer tokens in memory and use a placeholder when copying curl commands.
