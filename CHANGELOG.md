# Changelog

## SDK changelogs

- [Python](python/CHANGELOG.md)
- [Rust](rust/CHANGELOG.md)
- [TypeScript](typescript/CHANGELOG.md)

## Documentation

- Reorganise the documentation portal around a single entry path: install and first run,
  how the surfaces work, how to choose one, and a glossary.
- Add a cross-surface reference for packages and imports, plus a troubleshooting and FAQ
  page.
- Give every surface an overview page for orientation and a separate reference page where
  one is needed (CLI command reference).
- Point links at the unified repository, the APStack organisation, and the current
  documentation site.

## Repository changes

- Consolidate the Toolkit, MCP, A2A, and CLI repositories, with shared conformance fixtures and one source for A2A Explorer.
- Gate every SDK source tree with `apdev-rs check-chars` in the `Source characters` workflow, and keep the one test fixture that holds CJK text in escape form.
- Verify each language release against its selected downstream consumers and record its archive digests and registry results.

The [migration guide](docs/migration/unified-sdk.md) maps earlier package names and installation commands. The [original repositories](migration/sources.tsv) contain earlier changes.
