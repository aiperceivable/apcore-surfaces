"""Paths shared by the unified Python test suite."""

from pathlib import Path

REPOSITORY = Path(__file__).resolve().parents[2]
PYTHON_ROOT = REPOSITORY / "python"


def shared_fixtures(component: str) -> Path:
    return REPOSITORY / "conformance" / component / "fixtures"
