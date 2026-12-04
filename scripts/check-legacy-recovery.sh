#!/usr/bin/env bash
set -euo pipefail

language=${1:?usage: check-legacy-recovery.sh python|rust|typescript}
root=$(cd "$(dirname "$0")/.." && pwd)
temporary=$(mktemp -d)
trap 'rm -rf "$temporary"' EXIT
cd "$temporary"
mkdir extensions

case "$language" in
    python)
        uv venv --python 3.12 env
        uv pip install --python env/bin/python 'apcore==0.34.0' 'apcore-toolkit==0.16.0' \
            'apcore-mcp==0.24.0' 'apcore-a2a==0.9.0' 'apcore-cli==0.15.0'
        uv pip check --python env/bin/python
        bin="$temporary/env/bin"
        APCORE_EXTENSIONS_ROOT="$root/python/examples/cli/extensions" "$bin/apcore-cli" math add --a 5 --b 10
        ;;
    typescript)
        npm install --no-audit --no-fund --ignore-scripts --omit=optional \
            'apcore-js@0.34.0' 'apcore-toolkit@0.16.0' 'apcore-mcp@0.24.0' 'apcore-a2a@0.9.0' 'apcore-cli@0.15.0'
        bin="$temporary/node_modules/.bin"
        node --input-type=module <<'JS'
import assert from 'node:assert/strict';
import { createCli } from 'apcore-cli';
import { Registry } from 'apcore-js';
assert.equal(typeof createCli, 'function');
assert.equal(typeof new Registry().list, 'function');
JS
        ;;
    rust)
        export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-"$temporary/target"}
        cargo install --locked --root "$temporary/cargo" apcore-mcp --version '=0.24.0'
        cargo install --locked --root "$temporary/cargo" apcore-a2a --version '=0.9.0'
        cargo install --locked --root "$temporary/cargo" apcore-cli --version '=0.15.0'
        bin="$temporary/cargo/bin"
        APCORE_EXTENSIONS_ROOT="$root/rust/examples/cli/extensions" "$bin/apcore-cli" math.add --a 5 --b 10
        ;;
    *)
        echo "Unknown recovery language: $language" >&2
        exit 2
        ;;
esac

for command in apcore-mcp apcore-a2a apcore-cli; do
    "$bin/$command" --help
done
