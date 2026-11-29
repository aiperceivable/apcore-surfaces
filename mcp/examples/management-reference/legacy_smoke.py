"""Connect an official MCP 1.x client to the SDK 2.x reference over stdio."""

import argparse
import json
from pathlib import Path

import anyio
from mcp.client.stdio import stdio_client
from pydantic import AnyUrl

from mcp import ClientSession, StdioServerParameters


async def verify(server_python: str) -> None:
    server = Path(__file__).with_name("server.py").resolve()
    params = StdioServerParameters(
        command=server_python,
        args=[str(server), "--advertise-management", "--enable-control", "--role", "operator"],
    )
    with anyio.fail_after(15):
        async with stdio_client(params) as (read, write), ClientSession(read, write) as session:
            handshake = await session.initialize()
            assert handshake.protocolVersion == "2025-11-25"
            assert handshake.capabilities.extensions["com.aiperceivable/management"] == {
                "surfaces": ["health", "usage", "manifest", "control"],
                "protocolVersion": "1.30.0",
            }
            health = await session.read_resource(AnyUrl("apcore://system.health.summary"))
            assert health.contents
            result = await session.call_tool(
                "system.control.toggle_feature",
                {"module_id": "system.manifest.search", "enabled": False, "reason": "Legacy SDK smoke test"},
            )
            assert result.isError
            assert json.loads(result.content[0].text) == {"code": "APPROVAL_DENIED"}
    print("MCP 1.x client: initialize, extension settings, health read, and fail-closed approval passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("server_python", help="Path to the Python interpreter with the reference dependencies")
    anyio.run(verify, parser.parse_args().server_python)
