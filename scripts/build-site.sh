#!/usr/bin/env bash
set -euo pipefail

root_only=false
if [[ "${1:-}" == "--root-only" ]]; then
    root_only=true
    shift
fi

output=${1:?usage: build-site.sh [--root-only] OUTPUT_DIRECTORY}
repo=$(cd "$(dirname "$0")/.." && pwd)
mkdir -p "$output"
output=$(cd "$output" && pwd)

if [[ "$root_only" == false ]]; then
    for component in toolkit mcp a2a cli; do
        "$repo/scripts/build-docs.sh" "$component" "$output/$component"
    done
fi

mkdir -p "$output/assets"
cp "$repo/docs/index.html" "$repo/docs/styles.css" "$repo/docs/llms.txt" "$output/"
cp "$repo/docs/assets/favicon.svg" "$output/assets/favicon.svg"

python3 - "$repo" "$output" <<'PY'
from __future__ import annotations

import re
import sys
from html.parser import HTMLParser
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # pragma: no cover - Python < 3.11 fallback
    tomllib = None

COMPONENTS = ("toolkit", "mcp", "a2a", "cli")
repo = Path(sys.argv[1])
output = Path(sys.argv[2])
index_path = output / "index.html"
html = index_path.read_text(encoding="utf-8")


def read_project_metadata(pyproject_path: Path) -> tuple[str, list[str]]:
    raw = pyproject_path.read_text(encoding="utf-8")
    if tomllib is not None:
        data = tomllib.loads(raw)
        project = data["project"]
        return project["version"], list(project.get("dependencies", []))

    section = re.search(r"^\[project\]\s*\n(.*?)(?=^\[|\Z)", raw, re.MULTILINE | re.DOTALL)
    if not section:
        raise ValueError(f"Missing [project] section in {pyproject_path}")
    body = section.group(1)
    ver_match = re.search(r'^version\s*=\s*"([^"]+)"', body, re.MULTILINE)
    if not ver_match:
        raise ValueError(f"Missing project.version in {pyproject_path}")
    deps_match = re.search(r"^dependencies\s*=\s*\[(.*?)\]", body, re.MULTILINE | re.DOTALL)
    deps = re.findall(r'"([^"]+)"', deps_match.group(1)) if deps_match else []
    return ver_match.group(1), deps


def extract_core_support(dependencies: list[str], pyproject_path: Path) -> tuple[str, str | None]:
    for dep in dependencies:
        match = re.match(r"^apcore(?:\[[^\]]*\])?\s*([=<>!~].+)$", dep.strip())
        if not match:
            continue
        spec = match.group(1).strip()
        exact = re.fullmatch(r"==\s*([0-9][^\s,]*)", spec)
        if exact:
            return exact.group(1), exact.group(1)
        bounded = re.fullmatch(r">=\s*([0-9][^\s,]*)\s*,\s*<=\s*([0-9][^\s,]*)", spec)
        if bounded:
            return f"{bounded.group(1)} &ndash; {bounded.group(2)}", bounded.group(2)
        return spec, None
    raise ValueError(f"Missing apcore dependency in {pyproject_path}")


def replace_required(text: str, pattern: str, replacement: str, label: str) -> str:
    updated, count = re.subn(pattern, replacement, text)
    if count == 0:
        raise ValueError(f"Expected placeholder not found in {index_path}: {label}")
    return updated


core_targets: list[str] = []
for component in COMPONENTS:
    pyproject = repo / component / "python" / "pyproject.toml"
    version, dependencies = read_project_metadata(pyproject)
    core_display, core_upper = extract_core_support(dependencies, pyproject)
    if component != "toolkit" and core_upper:
        core_targets.append(core_upper)

    html = replace_required(
        html,
        rf'(data-component-version="{component}"[^>]*>)(v?)[^<]+(<)',
        rf"\g<1>\g<2>{version}\g<3>",
        f'data-component-version="{component}"',
    )
    html = replace_required(
        html,
        rf'(data-core-support="{component}"[^>]*>)[^<]+(<)',
        rf"\g<1>{core_display}\g<2>",
        f'data-core-support="{component}"',
    )

if core_targets:
    target_core = core_targets[0]
    if len(set(core_targets)) != 1:
        raise ValueError(f"Divergent surface Core targets: {core_targets}")
    html = replace_required(
        html,
        r"(data-core-target[^>]*>)[^<]+(<)",
        rf"\g<1>{target_core}\g<2>",
        "data-core-target",
    )

index_path.write_text(html, encoding="utf-8")


class LinkValidator(HTMLParser):
    def __init__(self) -> None:
        super().__init__()
        self.ids: set[str] = set()
        self.hrefs: list[str] = []
        self.srcs: list[str] = []

    def handle_starttag(self, tag: str, attrs: list[tuple[str, str | None]]) -> None:
        attr_map = dict(attrs)
        if attr_map.get("id"):
            self.ids.add(attr_map["id"])
        if attr_map.get("href"):
            self.hrefs.append(attr_map["href"])
        if attr_map.get("src"):
            self.srcs.append(attr_map["src"])


validator = LinkValidator()
validator.feed(html)

for href in validator.hrefs:
    if href.startswith(("http://", "https://")) or href == "./":
        continue
    if href.startswith("#"):
        if href[1:] not in validator.ids:
            raise ValueError(f"Broken anchor link in index.html: {href}")
        continue
    if (output / href).is_file():
        continue
    comp, _, rest = href.partition("/")
    if comp not in COMPONENTS:
        raise ValueError(f"Unexpected local href in index.html: {href}")
    if rest in ("", "llms-full.txt"):
        continue
    if rest == "llms.txt":
        if not (repo / comp / "llms.txt").is_file():
            raise ValueError(f"Missing llms.txt source for href {href}")
        continue
    md_target = repo / comp / "docs" / (rest.rstrip("/") + ".md")
    if not md_target.is_file():
        raise ValueError(f"Missing target doc for href {href}: {md_target}")

for src in validator.srcs:
    if (output / src).is_file():
        continue
    comp, _, rest = src.partition("/")
    if comp in COMPONENTS and (repo / comp / Path(rest).name).is_file():
        continue
    raise ValueError(f"Missing local asset for src in index.html: {src}")
PY
