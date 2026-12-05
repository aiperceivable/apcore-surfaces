---
description: "Install APCore Surfaces in Python, TypeScript, or Rust, verify the commands, and start your first MCP server, A2A agent, or CLI in five minutes."
---

# Install and first run

`apcore-surfaces` is the package name on PyPI, npm, and crates.io. One install gives you
the Toolkit and the MCP, A2A, and CLI adapters for your language. Nothing about your
modules changes.

New here? Read [How APCore Surfaces works](concepts.md) first — five terms, two minutes —
or jump straight to [Choose your surface](choose-surface.md) if you only want one adapter.

## Before you start

1. **A language runtime** — Python 3.11+, Node.js 20.10+, or Rust 1.88+.
2. **Core** — the runtime that defines, registers, and executes modules, and applies
   validation, authorization, and approval. Surfaces brings a compatible Core with it; you
   only declare Core yourself if your code imports it directly.
3. **Something to expose** — an APCore project with an extensions directory, or an
   OpenAPI 3.0/3.1 document if you want the MCP or A2A OpenAPI backend.

For a Core-only project — defining and running capabilities in code with no protocol —
install Core alone:

=== "Python"

    ```bash
    python -m pip install apcore
    ```

=== "TypeScript"

    ```bash
    npm install apcore-js
    ```

=== "Rust"

    ```bash
    cargo add apcore
    ```

The [Core quickstart](https://apcore.apstack.org/getting-started/) builds a governed
module in five minutes if you do not have one yet.

## Install Surfaces

=== "Python"

    The base install includes the Toolkit. Add an extra for each adapter you use.

    ```bash
    python -m pip install 'apcore==0.34.1' 'apcore-surfaces[mcp,a2a,cli]==0.1.0'
    ```

    Replace `python -m pip` with `uv add` or `poetry add` if that is how your project
    manages dependencies; the requirement strings are the same.

=== "TypeScript"

    One install supplies the Toolkit and all three adapters; adapters are separate
    subpath exports.

    ```bash
    npm install apcore-js@0.34.1 apcore-surfaces@0.1.0
    ```

    Browser and worker code imports the Toolkit from `apcore-surfaces/toolkit/browser`.

=== "Rust"

    The base crate includes the Toolkit; Cargo features enable the adapters and their
    binaries.

    ```bash
    cargo add 'apcore@=0.34.1'
    cargo add 'apcore-surfaces@=0.1.0' --features mcp,a2a,cli
    ```

## Confirm the install

=== "Python"

    ```bash
    mkdir -p extensions
    apcore-mcp --help
    apcore-a2a --help
    apcore-cli --help
    ```

    The three commands come from the package scripts. If a command is missing, the
    matching extra is not installed.

=== "TypeScript"

    ```bash
    mkdir -p extensions
    npm exec -- apcore-mcp --help
    npm exec -- apcore-a2a --help
    npm exec -- apcore-cli --help
    ```

=== "Rust"

    Binaries are installed separately from the library dependency.

    ```bash
    cargo install apcore-surfaces --version '=0.1.0' --locked --features mcp,a2a,cli --bins
    apcore-mcp --help
    apcore-a2a --help
    apcore-cli --help
    ```

    The Rust `apcore-mcp` binary serves OpenAPI backends (`--from-openapi`) and rejects
    `--extensions-dir`; native Rust modules are served by building `APCoreMCP` in code.

## Your first run

### Option A: drive existing modules from a terminal

Fastest path — no code to write. If you do not have modules yet, point at the examples
that ship with the repository:

```bash
clone_dir=$(mktemp -d)
git clone --depth 1 https://github.com/apstack/apcore-surfaces.git "$clone_dir"
export APCORE_EXTENSIONS_ROOT="$clone_dir/python/examples/cli/extensions"

apcore-cli apcli list
apcore-cli apcli describe math.add
apcore-cli math add --a 5 --b 10
# {"sum": 15}
```

With your own modules, set `APCORE_EXTENSIONS_ROOT` (or pass `--extensions-dir`) and run
the same commands. Continue with the [CLI quickstart](cli/getting-started.md).

### Option B: serve modules to an AI client over MCP

```bash
# stdio, for Claude Desktop and similar clients
apcore-mcp --extensions-dir ./extensions
```

Rust differs: the standalone `apcore-mcp` binary serves OpenAPI backends only
(`apcore-mcp --from-openapi ./openapi.yaml`) and rejects `--extensions-dir`; serve native
Rust modules by building `APCoreMCP` in code. See [Packages and imports](reference/packages.md#command-line-entry-points).

Then add the server to the client's configuration (absolute path):

```json
{
  "mcpServers": {
    "apcore": {
      "command": "apcore-mcp",
      "args": ["--extensions-dir", "/absolute/path/to/extensions"]
    }
  }
}
```

Continue with the [MCP quickstart](mcp/getting-started.md).

### Option C: serve modules to other agents over A2A

```bash
apcore-a2a serve --extensions-dir ./extensions --name "My Agent" --port 8000
curl -s http://localhost:8000/.well-known/agent-card.json | jq .name
```

`serve` is the Python and TypeScript spelling. The Rust binary has no `serve` subcommand:
pass the same flags directly (`apcore-a2a --extensions-dir ./extensions --name "My
Agent" --port 8000`).

Continue with the [A2A quickstart](a2a/getting-started.md).

### Option D: build your own adapter or metadata pipeline

```python
from apcore_surfaces.toolkit import BaseScanner, ScannedModule
```

Continue with the [Toolkit quickstart](toolkit/getting-started.md).

## Import paths at a glance

| API | Python | TypeScript | Rust |
| --- | --- | --- | --- |
| Core | `apcore` | `apcore-js` | `apcore` |
| Toolkit | `apcore_surfaces.toolkit` | `apcore-surfaces/toolkit` | `apcore_surfaces::toolkit` |
| MCP | `apcore_surfaces.mcp` | `apcore-surfaces/mcp` | `apcore_surfaces::mcp` |
| A2A | `apcore_surfaces.a2a` | `apcore-surfaces/a2a` | `apcore_surfaces::a2a` |
| CLI | `apcore_surfaces.cli` | `apcore-surfaces/cli` | `apcore_surfaces::cli` |

The TypeScript package root re-exports the Toolkit. Full extras, features, and subpath
details are in [Packages and imports](reference/packages.md).

## Where to go next

<div class="grid cards" markdown>

-   :material-compass-outline:{ .lg .middle } **Not sure which adapter?**

    ---

    Match the caller you need to support to the surface that serves it.

    [:octicons-arrow-right-24: Choose your surface](choose-surface.md)

-   :material-cube-outline:{ .lg .middle } **Learn the model**

    ---

    Modules, registries, executors, display overlays, and why governance never moves.

    [:octicons-arrow-right-24: How Surfaces works](concepts.md)

-   :material-lifebuoy:{ .lg .middle } **Something failed?**

    ---

    Install, discovery, approval, and connection problems, with the fix for each.

    [:octicons-arrow-right-24: Troubleshooting](troubleshooting.md)

</div>

## Upgrading from the separate packages

The pre-unification `apcore-toolkit`, `apcore-mcp`, `apcore-a2a`, and `apcore-cli`
distributions are replaced by `apcore-surfaces`. The command names stay the same. The
[migration guide](migration/unified-sdk.md) maps old dependencies, imports, Python extras,
and Rust features to their replacements.
