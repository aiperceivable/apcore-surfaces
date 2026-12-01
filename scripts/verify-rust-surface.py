"""Run ordinary Rust CI against published crates.io Core or pinned local prerelease inputs."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import tarfile
import tempfile
import tomllib
from pathlib import Path
from shutil import copyfile

CRATES_IO_SOURCE = "registry+https://github.com/rust-lang/crates.io-index"


def verify(
    component: str,
    mode: str,
    core: Path | None = None,
    *,
    macros: Path | None = None,
    typed_example: Path | None = None,
) -> None:
    if typed_example is not None and (component != "mcp" or mode != "candidate" or macros is None):
        raise ValueError("The typed example requires the MCP candidate and its macro crate")
    repo = Path(__file__).resolve().parents[1]
    if core is not None:
        core = core.resolve(strict=True)
    with tempfile.TemporaryDirectory(prefix="surface-rust-ci-") as temporary:
        scratch = Path(temporary).resolve()
        # Cargo path patches replace registry entries in the lock. Keep
        # that lock in a disposable snapshot, including for crate packaging.
        archive = scratch / "source.tar"
        # The release lock belongs to the exported crate. Exclude the root
        # workspace manifest so Cargo continues using the component's lock.
        subprocess.run(
            ["git", "archive", "--output", archive, "HEAD", *sorted({component, "toolkit"})],
            cwd=repo,
            check=True,
        )
        with tarfile.open(archive) as source:
            source.extractall(scratch, filter="data")
        archive.unlink()

        crate = scratch / component / "rust"
        toolkit = scratch / "toolkit" / "rust"
        expected: dict[str, Path] = {"apcore-toolkit": toolkit}
        patches: list[str] = []
        if core is not None:
            expected["apcore"] = core
            patches += ["--config", f"patch.crates-io.apcore.path={json.dumps(core.as_posix())}"]
        if component != "toolkit":
            patches += ["--config", f"patch.crates-io.apcore-toolkit.path={json.dumps(toolkit.as_posix())}"]

        env = os.environ.copy()
        env.setdefault("CARGO_TARGET_DIR", str(repo / component / "rust" / "target"))
        host = next(
            line.removeprefix("host: ")
            for line in subprocess.check_output(["rustc", "-vV"], text=True, env=env).splitlines()
            if line.startswith("host: ")
        )
        lockfile = crate / "Cargo.lock"
        locked = tomllib.loads(lockfile.read_text(encoding="utf-8"))["package"]

        def metadata(extra: list[str]) -> list[dict]:
            return json.loads(subprocess.check_output(
                ["cargo", "metadata", *patches, "--all-features", "--format-version", "1", "--filter-platform", host, *extra],
                cwd=crate,
                env=env,
            ))["packages"]

        packages = metadata([])
        for name, path in expected.items():
            versions = [entry["version"] for entry in locked if entry["name"] == name]
            matches = [entry for entry in packages if entry["name"] == name]
            if (
                len(versions) != 1
                or len(matches) != 1
                or matches[0]["version"] != versions[0]
                or Path(matches[0]["manifest_path"]).resolve() != path / "Cargo.toml"
            ):
                raise ValueError(f"Expected one locked {name} version {versions!r} at {path}")
            print(f"Resolved {name} {versions[0]} at {matches[0]['manifest_path']}", flush=True)

        if core is None:
            core_versions = [entry["version"] for entry in locked if entry["name"] == "apcore"]
            core_matches = [entry for entry in packages if entry["name"] == "apcore"]
            if (
                len(core_versions) != 1
                or len(core_matches) != 1
                or core_matches[0]["version"] != core_versions[0]
                or core_matches[0].get("source") != CRATES_IO_SOURCE
            ):
                raise ValueError(f"Expected one registry apcore version {core_versions!r}, got {core_matches!r}")
            print(f"Resolved registry apcore {core_versions[0]} at {core_matches[0]['manifest_path']}", flush=True)

        # The path substitution must not advance or otherwise change any
        # locked dependencies. Only the local source identifiers disappear.
        for entry in locked:
            if entry["name"] in expected:
                entry.pop("source", None)
                entry.pop("checksum", None)
        if tomllib.loads(lockfile.read_text(encoding="utf-8"))["package"] != locked:
            raise ValueError("Cargo changed the locked dependency graph while applying the local inputs")

        if mode == "package":
            subprocess.run(["cargo", "package", *patches, "--locked"], cwd=crate, env=env, check=True)
            return
        if mode == "candidate":
            subprocess.run(["cargo", "test", *patches, "--locked", "--all-features"], cwd=crate, env=env, check=True)
            if typed_example is not None and macros is not None:
                # The Golden Path uses Core's optional macro feature. Keep it
                # out of the normal Surface dependency graph and run it only
                # after verifying and testing that locked graph above.
                macro = macros.resolve(strict=True)
                patches.extend(["--config", f"patch.crates-io.apcore-macros.path={json.dumps(macro.as_posix())}"])
                test = crate / "tests" / "candidate_typed_module.rs"
                if test.exists():
                    raise ValueError(f"Golden Path test already exists at {test}")
                copyfile(typed_example, test)
                feature = ["--features", "apcore/macros"]
                typed_packages = metadata(feature)
                for name, path in {**expected, "apcore-macros": macro}.items():
                    locations = [Path(entry["manifest_path"]).resolve() for entry in typed_packages if entry["name"] == name]
                    if locations != [path / "Cargo.toml"]:
                        raise ValueError(f"Golden Path did not resolve exactly one {name} at {path}")
                subprocess.run([
                    "cargo", "test", *patches, "--locked", "--all-features", *feature, "--test", "candidate_typed_module",
                ], cwd=crate, env=env, check=True)
            return
        commands = [
            ["clippy", "--locked", "--all-targets", "--all-features", "--", "-D", "warnings"],
            ["test", "--locked", "--all-features"],
        ]
        if component != "toolkit":
            commands.append(["build", "--locked", "--examples"])
        if component in {"toolkit", "a2a"}:
            commands.append(["check", "--locked", "--no-default-features"])
        for subcommand, *args in commands:
            subprocess.run(["cargo", subcommand, *patches, *args], cwd=crate, env=env, check=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("component", choices=["toolkit", "mcp", "a2a", "cli"])
    parser.add_argument("mode", choices=["source", "package", "candidate"])
    parser.add_argument("core", nargs="?", type=Path, default=None)
    parser.add_argument("--macros", type=Path)
    parser.add_argument("--typed-example", type=Path)
    options = parser.parse_args()
    verify(options.component, options.mode, options.core, macros=options.macros, typed_example=options.typed_example)
