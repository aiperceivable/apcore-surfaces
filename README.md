# APCore Surfaces

Toolkit and the MCP, A2A, and CLI integrations for the [APCore runtime](https://github.com/aiperceivable/apcore). Each component maintains Python, Rust, and TypeScript implementations and publishes them separately.

[Browse the APCore Surfaces documentation](https://aiperceivable.github.io/apcore-surfaces/).

| Component | Published package | Documentation | Shared conformance |
| --- | --- | --- | --- |
| Toolkit | `apcore-toolkit` | [Toolkit](https://aiperceivable.github.io/apcore-surfaces/toolkit/) | [Fixtures](toolkit/conformance/) |
| MCP | `apcore-mcp` | [MCP](https://aiperceivable.github.io/apcore-surfaces/mcp/) | [Fixtures](mcp/conformance/) |
| A2A | `apcore-a2a` | [A2A](https://aiperceivable.github.io/apcore-surfaces/a2a/) | [Fixtures](a2a/conformance/) |
| CLI | `apcore-cli` | [CLI](https://aiperceivable.github.io/apcore-surfaces/cli/) | [Fixtures](cli/conformance/) |

## Develop from one checkout

Run these commands from the repository root. The workspaces build against the
Toolkit source in this checkout.

| Language | Shared development workflow |
| --- | --- |
| Python | `uv sync --locked --all-packages --all-extras`, then run `uv run --no-sync python -m pytest` from a component's `python/` directory. The lock pins the Core source revision. |
| Rust | `cargo test --workspace --locked --all-features`. Before the pinned Core crate is available from crates.io, configure Cargo to use the local candidate registry. |
| TypeScript | `pnpm install --frozen-lockfile`, `pnpm -r build`, and `pnpm -r test`. Before the pinned Core tarball is available from npm, configure pnpm to use the local candidate registry. |

Rust and TypeScript component lockfiles pin the independent package graphs.
The distribution workflows verify component builds with these locks and the
published manifests' registry dependencies.

## Coordinated release candidates

| Component | PyPI, npm, and crates.io |
| --- | --- |
| Toolkit | `0.16.0` |
| MCP | `0.24.0` |
| A2A | `0.9.0` |
| CLI | `0.15.0` |

MCP, A2A, and CLI target Core `0.34.0` and use this Toolkit candidate where they
pin Toolkit. Toolkit also supports Core `0.33.0` as its minimum. See each package's
changelog for migration details and known limitations. The planned release order is
Core, Toolkit, then MCP, A2A, and CLI.

For release history from before consolidation, see [the source repository index](migration/sources.tsv). Each original repository retains its own tags and release notes.
