# APCore Surfaces

Toolkit and the MCP, A2A, and CLI integrations for the [APCore runtime](https://github.com/apstack/apcore). Each component maintains Python, Rust, and TypeScript implementations and publishes them separately.

[Browse the APCore Surfaces documentation](https://surfaces.apstack.org/).

| Component | Published package | Documentation | Shared conformance |
| --- | --- | --- | --- |
| Toolkit | `apcore-toolkit` | [Toolkit](https://surfaces.apstack.org/toolkit/) | [Fixtures](toolkit/conformance/) |
| MCP | `apcore-mcp` | [MCP](https://surfaces.apstack.org/mcp/) | [Fixtures](mcp/conformance/) |
| A2A | `apcore-a2a` | [A2A](https://surfaces.apstack.org/a2a/) | [Fixtures](a2a/conformance/) |
| CLI | `apcore-cli` | [CLI](https://surfaces.apstack.org/cli/) | [Fixtures](cli/conformance/) |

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
The adapter locks record the Toolkit `0.16.1` candidate archives until Toolkit
is published. Before publishing the adapters, refresh their standalone locks
against the downloaded registry packages to confirm the published checksums.

## Continuous integration

Source and distribution checks run for the affected language and component.
Changes to a component's `conformance/` directory run its Python, Rust, and
TypeScript checks. Toolkit implementation changes also run MCP, A2A, and CLI
for the same language. Changes to a language's workspace files run its full
component matrix. You can run each full matrix manually from GitHub Actions.

Pull requests build the affected documentation sites. On `main`, the Pages
workflow builds and publishes the combined site.

For Core candidate compatibility, manually run
[Core distribution verification](https://github.com/apstack/apcore/actions/workflows/packages.yml)
at the candidate commit. Supply its completed run ID to the
[Core candidate compatibility workflow](.github/workflows/core-candidate.yml).

## Coordinated release candidates

| Component | PyPI, npm, and crates.io |
| --- | --- |
| Toolkit | `0.16.1` |
| MCP | `0.24.0` |
| A2A | `0.9.0` |
| CLI | `0.15.0` |

MCP, A2A, and CLI target Core `0.34.1` and use this Toolkit candidate where they
pin Toolkit. Toolkit also supports Core `0.33.0` as its minimum. See each package's
changelog for migration details and known limitations. The planned release order is
Core, Toolkit, then MCP, A2A, and CLI.

For release history from before consolidation, see [the source repository index](migration/sources.tsv). Each original repository retains its own tags and release notes.
