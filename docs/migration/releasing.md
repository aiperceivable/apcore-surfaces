# Release the SDKs

Each SDK version comes from its package manifest. Update the manifest, lockfile as needed, and changelog for each SDK being released.

| SDK | Version source | Changelog | Git tag |
| --- | --- | --- | --- |
| Python | `python/pyproject.toml` | `python/CHANGELOG.md` | `surfaces/python/vX.Y.Z` |
| Rust | `rust/Cargo.toml` | `rust/CHANGELOG.md` | `surfaces/rust/vX.Y.Z` |
| TypeScript | `typescript/package.json` | `typescript/CHANGELOG.md` | `surfaces/typescript/vX.Y.Z` |

A run can use one tag or group several SDK tags on the same commit. A Python-only patch takes `{"python":"surfaces/python/v0.1.1"}` as the workflow input `tags`. For the first release, pass all three tags in one object.

```json
{
  "python": "surfaces/python/v0.1.0",
  "rust": "surfaces/rust/v0.1.0",
  "typescript": "surfaces/typescript/v0.1.0"
}
```

Run stable releases and release candidates in separate batches. Release candidate tags, npm versions, and Cargo versions use `X.Y.Z-rc.N`. Python uses `X.Y.ZrcN` in its manifest and distributions.

## Prepare and verify the selected SDKs

1. Run **Verify Surfaces release** with `tags` and `downstream_refs`. The latter is a JSON object with full commit SHAs for consumers of the selected SDKs. Wait for `surfaces-candidate-receipt`, which binds the tags, archive digests, and tested downstream commits. Release candidate checks select the exact prerelease in disposable copies of the consumers.
2. Publish the prepared archives for the selected SDKs. For crates.io, use the [same staging and toolchain](#package-the-rust-sdk) as the preparation workflow. Give any npm upload a temporary dist-tag while verification is pending.
3. Refresh the selected downstream locks using the exact published versions. Run the workflow again with the same `tags`, the successful preparation run ID in `artifact_run_id`, and the downstream commits containing the refreshed locks. Select **Download and verify the published artifacts**. The workflow reuses the prepared archives, checks their public registry digests, installs the selected packages, and verifies stable downstream commits with unmodified locks. Keep the preparation archives and receipt available for retries. A version with incorrect public bytes requires a new version.
4. After a stable run emits `surfaces-verified-receipt`, promote npm `latest` if TypeScript was selected and release the verified downstream commits.

| SDK | Downstream repositories |
| --- | --- |
| Python | `django-apcore`, `fastapi-apcore`, `flask-apcore`, `pydantic-ai-apcore`, `apflow`, and `workspace`. Include the workspace sibling commits for `apcore` and `mcp-embedded-ui-python`. |
| Rust | `axum-apcore` and `apexe`. |
| TypeScript | `hono-apcore`, `nestjs-apcore`, and `tiptap-apcore`. The workflow also checks their standalone demos. |

## Deploy the documentation

Use the stable verification run ID as `release_run_id` in the Pages workflow. Use an all-SDK receipt for the first deployment. On subsequent deployments, the workflow builds from the selected receipt's commit and carries forward the other versions from the last successful Pages deployment. The deployment record preserves those versions after Actions artifacts expire. Before a deployment record exists, Pages can also use retained receipts, with optional `previous_release_run_ids` to identify specific runs.

Before the first cutover, run `scripts/check-legacy-recovery.sh python`, `scripts/check-legacy-recovery.sh rust`, and `scripts/check-legacy-recovery.sh typescript`. These checks install the last standalone releases into temporary prefixes and exercise their command or import entry points.

To roll back a consumer, recreate its previous environment using the old package names and lockfile.

## Package the Rust SDK

`rust/` contains the Cargo project and lockfile. Prepare the crate from the repository root with the canonical Explorer and conformance fixtures copied into a temporary project directory:

```bash
staged_rust=$(mktemp -d)
export SOURCE_DATE_EPOCH=$(git log -1 --format=%ct)
python3 scripts/stage-rust-release.py "$staged_rust"
cargo +1.88.0 package --manifest-path "$staged_rust/Cargo.toml" --locked --all-features
```

The crate is written to `$staged_rust/target/package/` unless `CARGO_TARGET_DIR` is set. When publishing to crates.io, prepare the same staging directory from the tagged commit with the same timestamp, then use `cargo +1.88.0 publish --manifest-path "$staged_rust/Cargo.toml" --locked --all-features`.
