"""Regression test for EM-1: McpErrorFormatter canonical alias (CHANGELOG 0.14.0).

Both names must be importable from apcore_surfaces.mcp and apcore_surfaces.mcp.adapters.
"""

from __future__ import annotations


def test_mcp_error_formatter_importable_from_package_root():
    """McpErrorFormatter must be importable from the top-level package."""
    from apcore_surfaces.mcp import McpErrorFormatter  # noqa: F401


def test_mcp_error_formatter_importable_from_adapters():
    """McpErrorFormatter must be importable from apcore_surfaces.mcp.adapters."""
    from apcore_surfaces.mcp.adapters import McpErrorFormatter  # noqa: F401


def test_mcp_error_formatter_is_alias_for_mcp_error_formatter():
    """McpErrorFormatter must refer to the same class as MCPErrorFormatter."""
    from apcore_surfaces.mcp import MCPErrorFormatter, McpErrorFormatter

    assert McpErrorFormatter is MCPErrorFormatter


def test_mcp_error_formatter_in_package_all():
    """McpErrorFormatter must be in apcore_surfaces.mcp.__all__."""
    import apcore_surfaces.mcp

    assert "McpErrorFormatter" in apcore_surfaces.mcp.__all__


def test_mcp_error_formatter_in_adapters_all():
    """McpErrorFormatter must be in apcore_surfaces.mcp.adapters.__all__."""
    import apcore_surfaces.mcp.adapters

    assert "McpErrorFormatter" in apcore_surfaces.mcp.adapters.__all__
