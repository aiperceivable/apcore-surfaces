"""Adapters: schema conversion, annotation mapping, error mapping, ID normalization, approval, formatter."""

from apcore_surfaces.mcp.adapters.annotations import AnnotationMapper
from apcore_surfaces.mcp.adapters.approval import ElicitationApprovalHandler
from apcore_surfaces.mcp.adapters.errors import ErrorMapper
from apcore_surfaces.mcp.adapters.formatter import MCPErrorFormatter, McpErrorFormatter, register_mcp_formatter
from apcore_surfaces.mcp.adapters.id_normalizer import ModuleIDNormalizer

__all__ = [
    "AnnotationMapper",
    "ElicitationApprovalHandler",
    "ErrorMapper",
    "MCPErrorFormatter",
    "McpErrorFormatter",
    "ModuleIDNormalizer",
    "register_mcp_formatter",
]
