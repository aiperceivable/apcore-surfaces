#!/usr/bin/env python3
"""Resolve verified SDK versions for the shared Surfaces documentation site."""

import json
import re
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory

from release import COMMIT_PATTERN, NAME, SDK_REGISTRIES, STABLE_VERSION_PATTERN, validate_manifest, verify_manifest


RECEIPT = "surfaces-verified-receipt"
RELEASE_WORKFLOW = ".github/workflows/release.yml"
PAGES_WORKFLOW = ".github/workflows/pages.yml"
DEPLOYMENT_ENVIRONMENT = "surfaces-pages-versions"
DEPLOYMENT_TASK = "record-pages-versions"
ACTIONS_BOT = "github-actions[bot]"
INITIAL_COMMIT = "c5c2644381b9f525b5fb491d39a401e1e1dd8892"
INITIAL_VERSION = "0.1.0"
INITIAL_FILES = {
    "pypi": {
        "apcore_surfaces-0.1.0-py3-none-any.whl": "1e56f5c9cbbde2fd53ff762da5f9973f1ea37cf610484fe22e8e9abdaa99ad07",
        "apcore_surfaces-0.1.0.tar.gz": "6cf3d6efecb977b77306f1a40fcdba0a50faf58eba568b18a7fc058ffc3a1019",
    },
    "crates.io": {"apcore-surfaces-0.1.0.crate": "d0b6d7aacde8e05811255c658af92e4b7d8311da9def34cf8665fce7beaf4d78"},
    "npm": {"apcore-surfaces-0.1.0.tgz": "a2a45fd69c62ac7681960ce24d7af5a4e6bb8ccc60ff6c8ee1af6cc20b18d0c2"},
}


def run_id(value: str | int) -> str:
    value = str(value)
    if not re.fullmatch(r"[1-9][0-9]*", value):
        raise ValueError(f"Invalid release verification run ID: {value}")
    return value


def gh_json(path: str) -> dict | list:
    return json.loads(subprocess.check_output(["gh", "api", path]))


def successful_workflow(repo: str, workflow: str, workflow_run: str) -> bool:
    run = gh_json(f"repos/{repo}/actions/runs/{workflow_run}")
    events = {"workflow_dispatch", "workflow_run"} if workflow == PAGES_WORKFLOW else {"workflow_dispatch"}
    return (
        run.get("path") == workflow
        and run.get("event") in events
        and run.get("conclusion") == "success"
        and (run.get("head_repository") or {}).get("full_name") == repo
    )


def verified_release(repo: str, release_run: str) -> dict:
    if not successful_workflow(repo, RELEASE_WORKFLOW, release_run):
        raise ValueError(f"Run {release_run} is not a successful Surfaces release workflow in {repo}")

    with TemporaryDirectory() as directory:
        subprocess.run(
            ["gh", "run", "download", release_run, "--repo", repo, "--name", RECEIPT, "--dir", directory],
            check=True,
        )
        receipt = json.loads((Path(directory) / "receipt.json").read_text())

    validate_manifest(receipt)
    versions = receipt["versions"]
    statuses = {SDK_REGISTRIES[sdk]: {"status": "verified"} for sdk in versions}
    if receipt.get("registries") != statuses or any("-rc." in version for version in versions.values()):
        raise ValueError(f"Run {release_run} does not verify stable releases for every selected SDK")
    return receipt


def recent_receipt_runs(repo: str) -> list[str]:
    artifacts = gh_json(f"repos/{repo}/actions/artifacts?name={RECEIPT}&per_page=100")["artifacts"]
    newest_first = sorted(artifacts, key=lambda artifact: (artifact["created_at"], artifact["id"]), reverse=True)
    return [
        run_id(artifact["workflow_run"]["id"])
        for artifact in newest_first
        if artifact["name"] == RECEIPT and not artifact["expired"] and artifact.get("workflow_run")
    ]


def latest_deployed_versions(repo: str) -> dict[str, str]:
    query = f"environment={DEPLOYMENT_ENVIRONMENT}&task={DEPLOYMENT_TASK}&per_page=100"
    deployments = gh_json(f"repos/{repo}/deployments?{query}")
    for deployment in deployments:
        if (
            deployment.get("environment") != DEPLOYMENT_ENVIRONMENT
            or deployment.get("task") != DEPLOYMENT_TASK
            or (deployment.get("creator") or {}).get("login") != ACTIONS_BOT
        ):
            continue
        statuses = gh_json(f"repos/{repo}/deployments/{deployment['id']}/statuses?per_page=1")
        if not statuses:
            continue
        status = statuses[0]
        if status.get("state") != "success" or (status.get("creator") or {}).get("login") != ACTIONS_BOT:
            continue
        payload = deployment["payload"]
        if isinstance(payload, str):
            payload = json.loads(payload)
        workflow_run = run_id(payload["workflow_run"])
        if not successful_workflow(repo, PAGES_WORKFLOW, workflow_run):
            continue
        commit = payload.get("commit")
        versions = payload.get("versions")
        if (
            not isinstance(commit, str) or not re.fullmatch(COMMIT_PATTERN, commit)
            or commit != deployment.get("sha")
            or not isinstance(versions, dict) or versions.keys() != SDK_REGISTRIES.keys()
            or any(not isinstance(version, str) or not re.fullmatch(STABLE_VERSION_PATTERN, version)
                   for version in versions.values())
        ):
            raise ValueError(f"Invalid verified versions in Pages deployment {deployment['id']}")
        return versions
    return {}


def version_key(version: str) -> tuple[int, ...]:
    return tuple(map(int, version.split(".")))


def resolve_versions(repo: str, main_run: str, previous_runs: list[str]) -> dict:
    main = verified_release(repo, main_run)
    versions = main["versions"].copy()
    seen = {main_run}

    deployed = latest_deployed_versions(repo)
    for sdk, version in deployed.items():
        if sdk in versions and version_key(versions[sdk]) < version_key(version):
            raise ValueError(f"{sdk} {versions[sdk]} is older than the deployed version {version}")

    def carry_forward(previous_versions: dict[str, str]) -> None:
        for sdk, version in previous_versions.items():
            if sdk not in main["versions"] and (sdk not in versions or version_key(version) > version_key(versions[sdk])):
                versions[sdk] = version

    carry_forward(deployed)
    for previous in previous_runs:
        if previous not in seen:
            carry_forward(verified_release(repo, previous)["versions"])
            seen.add(previous)

    if versions.keys() != SDK_REGISTRIES.keys():
        for previous in recent_receipt_runs(repo):
            if previous in seen:
                continue
            seen.add(previous)
            try:
                carry_forward(verified_release(repo, previous)["versions"])
            except ValueError as error:
                print(f"Skipping historical receipt from run {previous}: {error}", file=sys.stderr)
            if versions.keys() == SDK_REGISTRIES.keys():
                break

    # The first unified releases predate workflow receipts. Recheck only the
    # recorded public 0.1.0 archives still needed for the initial deployment.
    if repo == "apstack/apcore-surfaces" and (missing := SDK_REGISTRIES.keys() - versions.keys()):
        baseline = {
            "package": NAME,
            "commit": INITIAL_COMMIT,
            "versions": {sdk: INITIAL_VERSION for sdk in sorted(missing)},
            "tags": {sdk: f"surfaces/{sdk}/v{INITIAL_VERSION}" for sdk in sorted(missing)},
            "files": {SDK_REGISTRIES[sdk]: INITIAL_FILES[SDK_REGISTRIES[sdk]] for sdk in sorted(missing)},
        }
        statuses = verify_manifest(baseline)["registries"]
        carry_forward({
            sdk: INITIAL_VERSION for sdk in missing
            if statuses.get(SDK_REGISTRIES[sdk], {}).get("status") == "verified"
        })

    if missing := SDK_REGISTRIES.keys() - versions.keys():
        languages = ", ".join(sorted(missing))
        raise ValueError(f"No previously deployed or retained stable release receipt for {languages}. "
                         "Supply previous_release_run_ids.")
    return {"commit": main["commit"], "selected_versions": main["versions"], "versions": versions}


def main(repo: str, release_run: str, previous_release_runs: str) -> None:
    previous = json.loads(previous_release_runs or "[]")
    if not isinstance(previous, list):
        raise ValueError("previous_release_run_ids must be a JSON array of release workflow run IDs")
    result = resolve_versions(repo, run_id(release_run), [run_id(value) for value in previous])
    print(f"commit={result['commit']}")
    print(f"context={json.dumps(result, separators=(',', ':'))}")


if __name__ == "__main__":
    main(*sys.argv[1:])
