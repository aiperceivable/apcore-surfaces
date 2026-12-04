# Install and use APCore Surfaces

`apcore-surfaces` is the dependency name for external projects on PyPI, crates.io, and npm. The SDK bundles Toolkit, MCP, A2A, and CLI. Each language SDK has its own version.

APCore Core defines and registers application capabilities, executes them, and applies policies such as validation, authorization, and approval. Core is available as `apcore` on PyPI and crates.io and as `apcore-js` on npm. Install Core by itself to define and run capabilities in code. Add Surfaces to scan and format metadata, expose modules over MCP or A2A, or build a command-line interface. Surfaces brings in a compatible Core version automatically. If your own code imports Core, declare it directly in your project dependencies as well.

For a Core-only project, run `python -m pip install apcore`, `cargo add apcore`, or `npm install apcore-js` for your language.

## Package and import names

| API | Python | Rust | TypeScript |
| --- | --- | --- | --- |
| Core | `apcore` | `apcore` | `apcore-js` |
| Toolkit | `apcore_surfaces.toolkit` | `apcore_surfaces::toolkit` | `apcore-surfaces/toolkit` |
| MCP | `apcore_surfaces.mcp` | `apcore_surfaces::mcp` | `apcore-surfaces/mcp` |
| A2A | `apcore_surfaces.a2a` | `apcore_surfaces::a2a` | `apcore-surfaces/a2a` |
| CLI | `apcore_surfaces.cli` | `apcore_surfaces::cli` | `apcore-surfaces/cli` |

The code examples import Core and Surfaces directly. The commands use the first unified SDK release, Surfaces `0.1.0` with Core `0.34.1`. For a candidate build, use the archives from the [release verification workflow](migration/releasing.md#prepare-and-verify-the-selected-sdks).

## Install in your project

=== "Python"

    Requires Python 3.11 or later. The base install includes Toolkit. Add the `mcp`, `a2a`, or `cli` extra for each adapter you use.

    ```sh
    python -m pip install 'apcore==0.34.1' 'apcore-surfaces[mcp,a2a,cli]==0.1.0'
    ```

    ```python
    from apcore import Registry, Executor
    from apcore_surfaces.toolkit import OpenAPIScanner
    from apcore_surfaces.mcp import APCoreMCP
    from apcore_surfaces.a2a import A2AClient, serve
    from apcore_surfaces.cli import create_cli
    ```

=== "Rust"

    Requires Rust 1.88 or later. Toolkit is available by default. Enable the Cargo features for the adapters your application uses.

    ```sh
    cargo add 'apcore@=0.34.1'
    cargo add 'apcore-surfaces@=0.1.0' --features mcp,a2a,cli
    ```

    ```rust
    use apcore::{Executor, Registry};
    use apcore_surfaces::toolkit::OpenAPIScanner;
    use apcore_surfaces::mcp::APCoreMCP;
    use apcore_surfaces::a2a::{serve, A2AClient};
    use apcore_surfaces::cli::ApcliGroup;
    ```

=== "TypeScript"

    Requires Node.js 20.10 or later for the server adapters and commands. One npm install supplies Toolkit and all three adapters. Use `apcore-surfaces/toolkit/browser` for the Toolkit's browser and worker API.

    ```sh
    npm install apcore-js@0.34.1 apcore-surfaces@0.1.0
    ```

    ```typescript
    import { Registry, Executor } from "apcore-js";
    import { OpenAPIScanner } from "apcore-surfaces/toolkit";
    import { APCoreMCP } from "apcore-surfaces/mcp";
    import { A2AClient, serve } from "apcore-surfaces/a2a";
    import { createCli } from "apcore-surfaces/cli";
    ```

## Run the commands

`apcore-mcp` starts an MCP server, `apcore-a2a` starts an A2A agent server, and `apcore-cli` discovers and runs APCore modules. The commands are part of the Surfaces package. Call a remote agent from your application with `A2AClient`.

=== "Python"

    Run these commands in the environment where you installed the extras. The CLI looks for `./extensions` by default. Use your application's extensions directory or create one for this check.

    ```sh
    mkdir -p extensions
    apcore-mcp --help
    apcore-a2a --help
    apcore-cli --help
    ```

=== "Rust"

    Install the executables separately from the library dependency. Select their matching features.

    ```sh
    cargo install apcore-surfaces --version '=0.1.0' --locked --features mcp,a2a,cli --bins
    apcore-mcp --help
    apcore-a2a --help
    apcore-cli --help
    ```

=== "TypeScript"

    Run these commands from the npm project where you installed Surfaces. Use your application's extensions directory or create one for this check.

    ```sh
    mkdir -p extensions
    npm exec -- apcore-mcp --help
    npm exec -- apcore-a2a --help
    npm exec -- apcore-cli --help
    ```

## Build with each component

- [Core tutorial](https://apcore.apstack.org/getting-started/) defines, registers, and executes your first governed module.
- [Toolkit quickstart](toolkit/getting-started.md) scans metadata and builds a custom scanner.
- [MCP quickstart](mcp/getting-started.md) publishes modules as tools from a host or the command line.
- [A2A quickstart](a2a/getting-started.md) serves modules as agent skills and calls an agent.
- [CLI quickstart](cli/getting-started.md) runs and inspects modules. See the [CLI SDK usage examples](cli/index.md#programmatic-usage-library-embedding) for embedded hosts.
- [Migration guide](migration/unified-sdk.md) maps the earlier standalone packages to the unified SDK.
