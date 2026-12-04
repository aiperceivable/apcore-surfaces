# Examples

Runnable demos of **apcore-mcp** (Rust) with the Tool Explorer UI.

```
examples/
├── mcp-server/
│   ├── main.rs          # Unified launcher (registers modules, starts server)
│   └── modules.rs       # 3 example apcore modules
└── README.md
```

## Quick Start

```bash
# From the Rust SDK directory (rust/ in the checkout)
cargo run --features mcp --example mcp-server
```

Open http://127.0.0.1:8000/explorer to see the Tool Explorer UI.

### Enable JWT Authentication

```bash
APCORE_JWT_SECRET=my-secret cargo run --features mcp --example mcp-server
```

The server will print a sample token you can use for testing:

```bash
# Health check (always exempt)
curl http://localhost:8000/health

# Without token → 401
curl -X POST http://localhost:8000/mcp \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'

# With token → 200
curl -X POST http://localhost:8000/mcp \
  -H "Content-Type: application/json" \
  -H "Authorization: Bearer <sample-token>" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'
```

## Example Modules

| Module | Description | Tags |
|--------|-------------|------|
| `text.echo` | Echo input text back, optionally converting to uppercase | text, utility |
| `math.calc` | Basic arithmetic: add, subtract, multiply, divide | math, utility |
| `greeting` | Personalized greeting in different styles (friendly, formal, pirate) | text, fun |

These modules mirror the Python examples in `python/examples/mcp/extensions/` and illustrate how to:

1. Implement the `apcore::Module` trait in Rust
2. Register modules with a `Registry` and create an `Executor`
3. Expose them as MCP tools via `APCoreMCP` builder
4. Enable the Explorer UI for interactive testing
5. Optionally enable JWT authentication

## Testing with cURL

```bash
# Health check
curl http://localhost:8000/health

# List tools
curl -X POST http://localhost:8000/mcp \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'

# Call text.echo
curl -X POST http://localhost:8000/mcp \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"text.echo","arguments":{"text":"hello","uppercase":true}}}'

# Call math.calc
curl -X POST http://localhost:8000/mcp \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"math.calc","arguments":{"a":10,"b":3,"op":"mul"}}}'

# Call greeting
curl -X POST http://localhost:8000/mcp \
  -H "Content-Type: application/json" \
  -d '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"greeting","arguments":{"name":"World","style":"pirate"}}}'
```

## Architecture

```rust
// Create registry and register modules
let mut registry = Registry::new();
registry.register("text.echo", Box::new(TextEcho), descriptor)?;

// Create executor (owns registry)
let executor = Arc::new(Executor::new(registry, Config::default()));

// Build and serve
let mcp = APCoreMCP::builder()
    .backend(executor)
    .transport("streamable-http")
    .port(8000)
    .include_explorer(true)
    .allow_execute(true)
    .build()?;

mcp.serve()?;
```

This mirrors the Python example:

```python
registry = Registry(extensions_dir="./examples/extensions")
registry.discover()
serve(registry, transport="streamable-http", port=8000, explorer=True, allow_execute=True)
```

---

## Scenario coverage (cross-language)

| Scenario | Python | TypeScript | Rust |
|---|---|---|---|
| `mcp-server` (default unified demo) | ✓ | ✓ | ✓ — `cargo run --features mcp --example mcp-server` |
| `extensions/` (modules grouped per-file, registered as a sweep) | ✓ | ✓ | ✓ — `cargo run --features mcp --example extensions` |
| `binding_demo/` (`.binding.yaml`-driven, zero-code-intrusion modules) | ✓ | ✓ | ✓ — `cargo run --features mcp --example binding_demo` |

### `extensions/`

Each module lives in its own logical unit (`text.echo`, `math.calc`,
`greeting`) inside `examples/extensions/modules.rs`. The launcher
(`main.rs`) calls `register_all(&registry)` to enumerate them all in a
single sweep.

Python's equivalent (`extensions_dir="./examples/extensions"`) walks
the filesystem via apcore's directory discoverer. The Rust port uses
explicit enumeration for dependency-light startup; production code with
many modules should register a `Discoverer` impl on the Registry
instead of enumerating in-process.

### `binding_demo/`

Plain business logic in `myapp.rs` (no apcore imports), bound to MCP
tools via `extensions/*.binding.yaml`. The launcher loads YAML metadata
through `apcore-toolkit::BindingLoader` and registers a hand-written
Module trait impl per binding's `target` string.

Rust differs from Python here: Python uses runtime reflection
(`importlib`) to dispatch `myapp:convert_temperature` at call time, so
no per-binding wrapper is needed. Rust has no reflection, so each
binding's `target` is matched in `module_for_target()` and dispatched
through a thin `Module` impl that delegates to the plain function. The
binding YAML still drives metadata (description, tags, annotations).

Cross-reference: the equivalent Python examples are in
`python/examples/mcp/{extensions,binding_demo}/` and the TypeScript ones in
`typescript/examples/mcp/{extensions,binding_demo}/`. [B-006, B-007]
