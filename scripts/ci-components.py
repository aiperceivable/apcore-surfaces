"""Select affected Surface components from the GitHub Actions event diff."""

from __future__ import annotations

import argparse
import json
import os
import subprocess
from pathlib import Path

COMPONENTS = ("toolkit", "mcp", "a2a", "cli")
SHARED_INPUTS = {
    "python": {"pyproject.toml", "uv.lock"},
    "rust": {"Cargo.toml", "Cargo.lock", "scripts/verify-rust-surface.py"},
    "typescript": {"pnpm-lock.yaml", "pnpm-workspace.yaml", "scripts/verify-typescript-surface-package.sh"},
    "docs": {"scripts/build-docs.sh"},
}
DOC_FILES = {"mkdocs.yml", "README.md", "CHANGELOG.md", "llms.txt", "scripts/gen_llms_full.py"}


def changed_paths() -> list[str] | None:
    """Return None when a complete diff is unavailable or the run is manual."""
    event_name = os.environ["GITHUB_EVENT_NAME"]
    if event_name == "workflow_dispatch":
        return None

    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text(encoding="utf-8"))
    if event_name == "pull_request":
        pull_request = event["pull_request"]
        revisions = pull_request["base"]["sha"] + "..." + pull_request["head"]["sha"]
    elif event_name == "push":
        revisions = event["before"] + ".." + event["after"]
    else:
        raise ValueError(f"Unsupported event: {event_name}")

    # Disabling rename detection includes both paths when a file moves between components.
    result = subprocess.run(
        ["git", "diff", "--name-only", "-z", "--no-renames", revisions, "--"],
        capture_output=True,
        check=False,
    )
    if result.returncode != 0:
        print("::warning::Could not compare event commits, so all components will run.")
        return None
    return [os.fsdecode(path) for path in result.stdout.split(b"\0") if path]


def select_components(scope: str, paths: list[str] | None) -> list[str]:
    shared = SHARED_INPUTS[scope] | {".github/workflows/" + scope + ".yml", "scripts/ci-components.py"}
    if paths is None or shared.intersection(paths):
        return list(COMPONENTS)

    affected = set()
    for path in paths:
        component, _, relative = path.partition("/")
        if component not in COMPONENTS:
            continue
        if scope == "docs":
            if relative in DOC_FILES or relative == f"apcore-{component}-logo.svg" or relative.startswith("docs/"):
                affected.add(component)
        elif relative.startswith(scope + "/"):
            # All release components use the checked-out Toolkit of their language.
            if component == "toolkit":
                return list(COMPONENTS)
            affected.add(component)
        elif relative.startswith("conformance/"):
            affected.add(component)
        elif scope == "python" and component == "mcp" and relative.startswith("examples/management-reference/"):
            affected.add(component)
    return [component for component in COMPONENTS if component in affected]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("scope", choices=SHARED_INPUTS)
    args = parser.parse_args()
    components = select_components(args.scope, changed_paths())
    print("Components:", ", ".join(components) or "none")
    with Path(os.environ["GITHUB_OUTPUT"]).open("a", encoding="utf-8") as output:
        output.write(f"components={json.dumps(components)}\n")


if __name__ == "__main__":
    main()
