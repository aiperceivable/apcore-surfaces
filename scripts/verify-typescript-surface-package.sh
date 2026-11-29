#!/usr/bin/env bash
set -euo pipefail

component=${1:?Surface component is required}
core=${2:?Core tarball path or registry spec is required}
core_version=${3:?Expected Core version is required}
root=$(cd "$(dirname "$0")/.." && pwd)
temporary=$(mktemp -d)
trap 'rm -rf "$temporary"' EXIT

pnpm --dir "$root/$component/typescript" pack --pack-destination "$temporary"
if [[ "$component" != toolkit ]]; then
  pnpm --dir "$root/toolkit/typescript" pack --pack-destination "$temporary"
fi
archives=("$temporary"/*.tgz)
toolkit_archive=("$temporary"/apcore-toolkit-*.tgz)
cd "$temporary"
npm init -y
npm install --no-audit --no-fund "$core" "${archives[@]}"

node --input-type=module - "apcore-$component" "$core_version" "$core" "${toolkit_archive[0]}" <<'JS'
import assert from 'node:assert/strict';
import { readFileSync, realpathSync } from 'node:fs';
import { resolve } from 'node:path';

const [, , surface, coreVersion, coreSource, toolkitArchive] = process.argv;
const packages = JSON.parse(readFileSync('package-lock.json', 'utf8')).packages;

function installedPackage(name) {
  const top = `node_modules/${name}`;
  const instances = Object.keys(packages).filter(path => path === top || path.endsWith(`/${top}`));
  assert.deepEqual(instances, [top], `Expected one copy of ${name}`);
  return packages[top];
}

function assertArchive(metadata, archive) {
  assert.ok(metadata.resolved.startsWith('file:'));
  assert.equal(realpathSync(resolve(metadata.resolved.slice('file:'.length))), realpathSync(archive));
}

const core = installedPackage('apcore-js');
assert.equal(core.version, coreVersion);
if (coreSource.endsWith('.tgz')) assertArchive(core, coreSource);
assertArchive(installedPackage('apcore-toolkit'), toolkitArchive);
await import(surface);
if (surface === 'apcore-toolkit') await import(`${surface}/browser`);
JS
