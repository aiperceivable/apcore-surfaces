#!/usr/bin/env python3
"""Test a Rust Surface with one exact Core distribution in a disposable checkout."""

from __future__ import annotations

import argparse
import hashlib
import json
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from pathlib import Path


def extract_package(archive: Path, root: Path, name: str, version: str) -> tuple[Path, str]:
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    print(f"{name} crate SHA-256 {digest}", flush=True)
    with tarfile.open(archive, "r:gz") as crate:
        crate.extractall(root, filter="data")
    package_dir = root / f"{name}-{version}"
    package = tomllib.loads((package_dir / "Cargo.toml").read_text())["package"]
    if (package["name"], package["version"]) != (name, version):
        raise ValueError(f"Expected {name} {version} in {archive}")
    return package_dir, digest


def verify_toolkit_minimum(repo: Path, root: Path, version: str) -> None:
    snapshot = root / "source.tar"
    subprocess.run(["git", "archive", "--output", snapshot, "HEAD", "toolkit"], cwd=repo, check=True)
    with tarfile.open(snapshot) as source:
        source.extractall(root, filter="data")
    toolkit = root / "toolkit" / "rust"
    # The release lock tracks the beta. Only the minimum-version test resolves
    # a different version, using the range declared in the real manifest.
    subprocess.run(["cargo", "update", "-p", "apcore", "--precise", version], cwd=toolkit, check=True)
    host = next(
        line.removeprefix("host: ")
        for line in subprocess.check_output(["rustc", "-vV"], text=True).splitlines()
        if line.startswith("host: ")
    )
    info = json.loads(subprocess.check_output([
        "cargo", "metadata", "--locked", "--format-version", "1", "--filter-platform", host,
    ], cwd=toolkit))
    cores = [p for p in info["packages"] if p["name"] == "apcore"]
    if len(cores) != 1 or cores[0]["version"] != version or not (cores[0]["source"] or "").startswith("registry+"):
        raise ValueError(f"Expected one registry apcore {version}, resolved {[(p['version'], p['source']) for p in cores]}")
    print(f"Resolved registry apcore {version} at {cores[0]['manifest_path']}", flush=True)
    subprocess.run(["cargo", "test", "--all-features", "--locked"], cwd=toolkit, check=True)


def verify(
    component: str,
    version: str,
    archive: Path | None,
    macro_archive: Path | None,
    typed_example: Path | None,
) -> None:
    repo = Path(__file__).resolve().parents[1]
    if typed_example is not None and (component != "mcp" or macro_archive is None):
        raise ValueError("The typed example requires the MCP candidate and its macro archive")
    with tempfile.TemporaryDirectory(prefix="surface-core-") as temp:
        root = Path(temp)
        if archive is None:
            if component != "toolkit" or macro_archive is not None:
                raise ValueError("Only the Toolkit minimum may be tested without a candidate archive")
            verify_toolkit_minimum(repo, root, version)
            return
        core, core_digest = extract_package(archive, root, "apcore", version)
        lock_path = repo / component / "rust" / "Cargo.lock"
        locked = tomllib.loads(lock_path.read_text())["package"]
        core_entries = [entry for entry in locked if entry["name"] == "apcore"]
        if len(core_entries) != 1 or core_entries[0].get("checksum") != core_digest:
            raise ValueError(f"The Core candidate archive does not match {lock_path}")
        args: list[str | Path] = [sys.executable, repo / "scripts" / "verify-rust-surface.py", component, "candidate", core]
        if macro_archive is not None:
            macro, macro_digest = extract_package(macro_archive, root, "apcore-macros", version)
            core_lock = tomllib.loads((core / "Cargo.lock").read_text())["package"]
            macro_entries = [entry for entry in core_lock if entry["name"] == "apcore-macros"]
            if len(macro_entries) != 1 or macro_entries[0].get("checksum") != macro_digest:
                raise ValueError("The macro candidate archive does not match the packaged Core lockfile")
            if typed_example is not None:
                args.extend(["--macros", macro, "--typed-example", typed_example])
        subprocess.run(args, cwd=repo, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("component", choices=["toolkit", "mcp", "a2a", "cli"])
    parser.add_argument("version")
    parser.add_argument("--archive", type=Path)
    parser.add_argument("--macro-archive", type=Path)
    parser.add_argument("--typed-example", type=Path)
    options = parser.parse_args()
    verify(options.component, options.version, options.archive, options.macro_archive, options.typed_example)
