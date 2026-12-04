<div align="center">
  <img src="./assets/apcore-mcp-logo.svg" alt="apcore-mcp logo" width="200"/>
</div>

# apcore-mcp

[![License](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](https://opensource.org/licenses/Apache-2.0)
[![Python Version](https://img.shields.io/badge/python-3.11%2B-blue)](https://github.com/apstack/apcore-surfaces/tree/main/python/src/apcore_surfaces/mcp)
[![TypeScript Version](https://img.shields.io/badge/TypeScript-Node_20.10%2B-blue)](https://github.com/apstack/apcore-surfaces/tree/main/typescript/src/mcp)
[![Rust Version](https://img.shields.io/badge/Rust-1.88%2B-blue)](https://github.com/apstack/apcore-surfaces/tree/main/rust/src/mcp)

> **Build once, invoke by Code or AI.**
> Same modules, same pipeline — an AI caller gets no shortcut.

**apcore-mcp** turns any [apcore](https://github.com/aiperceivable/apcore)-based project into an [MCP Server](https://modelcontextprotocol.io/) and [OpenAI tool](https://platform.openai.com/docs/guides/function-calling) provider — with **zero code changes** to your existing project.

```
┌──────────────────┐
│  django-apcore   │  ← your existing apcore project (unchanged)
│  nestjs-apcore   │
│  tiptap-apcore   │
│  ...             │
└────────┬─────────┘
         │  extensions directory
         ▼
┌──────────────────┐
│    apcore-mcp    │  ← just install & point to extensions dir
└───┬──────────┬───┘
    │          │
    ▼          ▼
  MCP       OpenAI
 Server      Tools
```

---

## Installation

=== "🐍 Python"

    ```bash
    pip install 'apcore-surfaces[mcp]'
    ```
    *Requires Python 3.11+ and Core 0.34.1.*

=== "📘 TypeScript"

    ```bash
    npm install apcore-surfaces
    ```
    *Requires Node.js 20.10+ and Core 0.34.1.*

=== "🦀 Rust"

    ```bash
    cargo add apcore-surfaces --features mcp
    ```
    *Requires Rust 1.88+ and Core 0.34.1.*

---

## Quick Start

### 1. Serve your modules via MCP

=== "🐍 Python"

    ```python
    from apcore_surfaces.mcp import APCoreMCP

    mcp = APCoreMCP("./extensions")

    # Launch as MCP Server over stdio
    mcp.serve()

    # Or with HTTP + Explorer UI
    mcp.serve(transport="streamable-http", port=8000, explorer=True)
    ```

=== "📘 TypeScript"

    ```typescript
    import { serve } from "apcore-surfaces/mcp";

    // Launch MCP server over stdio
    await serve("./extensions");

    // Launch over Streamable HTTP with Explorer UI
    await serve("./extensions", {
      transport: "streamable-http",
      port: 8000,
      explorer: true,
    });
    ```

=== "🦀 Rust"

    ```rust
    use apcore::{APCore, ModulePack};
    use apcore_surfaces::mcp::APCoreMCP;

    fn serve_pack(core: &APCore, pack: &ModulePack) -> Result<(), Box<dyn std::error::Error>> {
        pack.register(core)?;
        APCoreMCP::builder().backend(core.executor_arc()).build()?.serve()?;
        Ok(())
    }
    ```

    The [`ModulePack`](getting-started.md#3-programmatic-usage) API requires
    the Core `macros` feature. The Rust CLI
    serves OpenAPI backends through `--from-openapi` and rejects `--extensions-dir`.

=== "💻 CLI"

    ```bash
    # stdio (default)
    apcore-mcp --extensions-dir ./extensions

    # Streamable HTTP with Explorer UI
    apcore-mcp --extensions-dir ./extensions --transport streamable-http --port 8000 --explorer
    ```

    The commands above use the Python or TypeScript CLI. With the Rust CLI, use
    `apcore-mcp --from-openapi ./openapi.yaml`.

### 2. Export as OpenAI Tools

=== "🐍 Python"

    ```python
    from apcore_surfaces.mcp import APCoreMCP

    mcp = APCoreMCP("./extensions")
    tools = mcp.to_openai_tools()
    ```

=== "📘 TypeScript"

    ```typescript
    import { APCoreMCP } from "apcore-surfaces/mcp";

    const mcp = new APCoreMCP("./extensions");
    const tools = mcp.toOpenaiTools();
    ```

=== "🦀 Rust"

    ```rust
    use apcore_surfaces::mcp::APCoreMCP;

    let mcp = APCoreMCP::builder()
        .backend(executor)
        .build()?;
    //                          embed_annotations, strict
    let tools = mcp.to_openai_tools(false,             true)?;
    ```

Python and TypeScript default to strict OpenAI schemas. Rust's positional API
requires an explicit `strict` argument. Use `strict=False` in Python or
`{ strict: false }` in TypeScript to request permissive schemas.

---

## Key Features

- **🚀 Zero Intrusion**: Your apcore project needs no code changes, no imports, and no extra dependencies.
- **🔍 Auto-discovery**: Point to an extensions directory, and everything is automatically discovered and exposed *(Python and TypeScript; the Rust bridge needs a `Registry` you build in code — see the Quick Start note)*.
- **🌐 Triple Transport**: Supports `stdio` (for local LLMs), `Streamable HTTP`, and `SSE`.
- **🛠️ Tool Explorer**: Browser-based UI to browse schemas and test tools interactively (like Swagger UI for MCP).
- **🛡️ Security**: Built-in JWT authentication, PEM key support, and runtime approval elicitation.
- **🤖 AI Optimized**: Enriched metadata (`x-when-to-use`), error sanitization with AI guidance, and strict mode for OpenAI.
- **🔄 Dynamic**: Reflects module registrations/unregistrations at runtime without restarting.
- **📄 OpenAPI Backend**: Point the bridge at an `openapi.json` and every operation becomes an MCP tool, proxied over HTTP — no apcore project required *(0.20+; the first backend source with full Rust parity)*.

---

## Architecture

apcore-mcp acts as a protocol-specific adapter on top of the apcore Registry, mapping its metadata to MCP and OpenAI standards:

| apcore Concept | MCP Mapping | OpenAI Mapping |
|----------------|-------------|----------------|
| `module_id` | Tool name, **verbatim** — dots and all (`image.resize`); overridable via `display.mcp.alias` | `name` (dash-normalized: `image-resize`) |
| `description` | Tool description | `description` |
| `input_schema` | `inputSchema` | `parameters` |
| `annotations` | `ToolAnnotations` hints | Description suffixes (optional) |
| `metadata` | `_meta` fields | — |

---


## MCP input contract

MCP input schemas preserve the module runtime's optionality, nullable values,
defaults, references and free-form object behavior across Python, TypeScript and
Rust. Arguments pass through unchanged. OpenAI strict schema projection remains
specific to OpenAI tool exports. See the [factory contract](features/mcp-server-factory.md#mcp-input-schema-contract).

## Features & Specifications

The project is architected as a set of modular features, each with its own specification to ensure consistency across languages:

- **[Feature Overview](features/overview.md)** — Implementation roadmap & dependencies
- [Schema Converter](features/schema-converter.md) — Reference resolution for AI protocols
- [Annotation Mapper](features/annotation-mapper.md) — Behavioral hint translation
- [Execution Router](features/execution-router.md) — Dispatcher for the 11-step pipeline
- [Error Mapper](features/error-mapper.md) — Protocol-compliant error feedback
- [MCP Server Factory](features/mcp-server-factory.md) — Core server builder
- [OpenAI Converter](features/openai-converter.md) — Tool exporter for OpenAI
- [Extension Bridge](features/extension-bridge.md) — Wires apcore ExtensionManager into MCP pipeline
- [Transport Manager](features/transport-manager.md) — Stdio/HTTP connectivity
- [Registry Listener](features/registry-listener.md) — Hot-reloading capabilities
- [JWT Authenticator](features/jwt-authenticator.md) — Bearer token security
- [Approval Handler](features/approval-handler.md) — Human-in-the-loop elicitation
- [Async Task Bridge](features/async-task-bridge.md) — Routes async-hinted modules to apcore's AsyncTaskManager
- [Explorer UI](features/explorer-ui.md) — Interactive dev dashboard
- [Markdown](features/markdown.md) — Rich Markdown tool descriptions via apcore-toolkit
- [System Management Extension](features/system-management-extension.md) — `com.aiperceivable/management` MCP extension (Phase A)
- [ACL Builder](features/acl-builder.md) — `mcp.acl` → `apcore.ACL`, with apcore 0.29.0's pattern-array shape closure
- [OpenAPI Backend](features/openapi-backend.md) — Serve any OpenAPI 3.0/3.1 API as MCP tools

---

## Documentation

- **[Full Documentation Site](https://aiperceivable.github.io/apcore-mcp/)**
- **[Getting Started Guide](getting-started.md)** — Installation and basic setup
- [PRD](prd-apcore-mcp.md)
- [SRS](srs-apcore-mcp.md)
- [Tech Design](tech-design-apcore-mcp.md)

---

## Implementations

| Language | Repository | Package | Status |
|----------|-----------|---------|--------|
| Python | [apcore-mcp-python](https://github.com/apstack/apcore-surfaces/tree/main/python/src/apcore_surfaces/mcp) | `pip install 'apcore-surfaces[mcp]'` | ✅ Available |
| TypeScript | [apcore-mcp-typescript](https://github.com/apstack/apcore-surfaces/tree/main/typescript/src/mcp) | `npm install apcore-surfaces` | ✅ Available |
| Rust | [apcore-mcp-rust](https://github.com/apstack/apcore-surfaces/tree/main/rust/src/mcp) | `cargo add apcore-surfaces --features mcp` | ✅ Available |
| Go | apcore-mcp-go | — | Planned |

## License

This project is licensed under the **Apache License 2.0**. See the [LICENSE](https://github.com/apstack/apcore-surfaces/blob/main/mcp/LICENSE) file for details.
