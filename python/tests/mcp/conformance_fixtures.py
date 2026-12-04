"""Load the cross-language MCP conformance corpus."""

from __future__ import annotations

import json
import os
from pathlib import Path

from tests._paths import shared_fixtures


def load_fixture(name: str) -> dict:
    """Load a fixture, using an explicit directory when configured."""
    override = os.environ.get("APCORE_CONFORMANCE_FIXTURES")
    directory = Path(override) if override else shared_fixtures("mcp")
    with (directory / name).open(encoding="utf-8") as fixture:
        return json.load(fixture)
