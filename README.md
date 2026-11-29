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

## Beta.1 release candidate

| Component | PyPI | npm and crates.io |
| --- | --- | --- |
| Toolkit | `0.16.0b1` | `0.16.0-beta.1` |
| MCP | `0.24.0b1` | `0.24.0-beta.1` |
| A2A | `0.9.0b1` | `0.9.0-beta.1` |
| CLI | `0.15.0b1` | `0.15.0-beta.1` |

MCP, A2A, and CLI target Core `1.0.0-beta.1` and use this Toolkit candidate where they
pin Toolkit. Toolkit also supports Core `0.33.0` as its minimum. See each package's
changelog for migration details and known limitations. The planned release order is
Core, Toolkit, then MCP, A2A, and CLI. npm prereleases use the `beta` dist-tag.

For release history from before consolidation, see [the source repository index](migration/sources.tsv). Each original repository retains its own tags and release notes.
