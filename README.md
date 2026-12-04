# APCore Surfaces

The Toolkit, MCP, A2A, and CLI integrations for the [APCore runtime](https://github.com/apstack/apcore) ship together as `apcore-surfaces`. The Python, Rust, and TypeScript SDKs share a conformance corpus and release independently. All three first unified SDK releases target Core `0.34.1`.

[Install and use the SDK](docs/getting-started.md) · [Documentation](https://surfaces.apstack.org/) · [Migration guide](docs/migration/unified-sdk.md) · [Changelog](CHANGELOG.md)

| Surface | Documentation | Shared conformance |
| --- | --- | --- |
| Toolkit | [Toolkit](https://surfaces.apstack.org/toolkit/) | [Fixtures](conformance/toolkit/) |
| MCP | [MCP](https://surfaces.apstack.org/mcp/) | [Fixtures](conformance/mcp/) |
| A2A | [A2A](https://surfaces.apstack.org/a2a/) | [Fixtures](conformance/a2a/) |
| CLI | [CLI](https://surfaces.apstack.org/cli/) | [Fixtures](conformance/cli/) |

## Develop from one checkout

Each SDK directory holds its package manifest, lockfile, and changelog. The package manifest defines the SDK version. The repository root holds the shared assets, conformance fixtures, and release tooling. The commands below run from the repository root.

| Language | Install and test | Build a distribution |
| --- | --- | --- |
| Python | `uv sync --project python --locked --all-extras` and `uv run --project python --no-sync python -m pytest python/tests` | `uv build --project python --out-dir dist` |
| Rust | `cargo test --manifest-path rust/Cargo.toml --locked --all-features` | [Stage and package the crate](docs/migration/releasing.md#package-the-rust-sdk) |
| TypeScript | `pnpm --dir typescript install --frozen-lockfile`, `pnpm --dir typescript build`, and `pnpm --dir typescript test` | `pnpm --dir typescript pack` |

Run `scripts/build-site.sh _site` with MkDocs Material installed to build the documentation. The Core candidate workflow runs compatibility checks against a completed package verification run in the Core repository.

The [release workflow](docs/migration/releasing.md) accepts one or more SDK tags. [Original repositories and versions](migration/sources.tsv) provide the history for the individual packages.
