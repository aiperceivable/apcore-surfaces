"""Drive the official client and reference server over JSON-RPC stdio."""

import json
import sys
from pathlib import Path

import pytest
from mcp.client.stdio import StdioServerParameters
from mcp.shared.exceptions import MCPError

from mcp import Client

HERE = Path(__file__).resolve().parent
FIXTURE = json.loads((HERE.parents[2] / "conformance/mcp/fixtures/system_surface.json").read_text())
EXTENSION = FIXTURE["extension"]
HEALTH = "apcore://system.health.summary"
SEARCH = "system.manifest.search"
TOGGLE = "system.control.toggle_feature"
TOGGLE_INPUT = {"module_id": SEARCH, "enabled": False, "reason": "Reference test"}


@pytest.fixture
def anyio_backend():
    return "asyncio"


@pytest.fixture(params=[("auto", "2026-07-28"), ("legacy", "2025-11-25")])
def connection(request):
    mode, expected_version = request.param

    def connect(*args):
        process = StdioServerParameters(command=sys.executable, args=[str(HERE / "server.py"), *args])
        return Client(process, mode=mode, read_timeout_seconds=10)

    return connect, expected_version


pytestmark = pytest.mark.anyio


@pytest.mark.parametrize(
    ("args", "groups"),
    [
        (("--advertise-management", "--enable-control"), EXTENSION["surface_order"]),
        (("--advertise-management",), EXTENSION["surface_order"][:-1]),
        (("--advertise-management", "--disable-management", "--enable-control"), []),
        (("--enable-control",), []),
    ],
    ids=["full", "read-only", "disabled", "ordinary-discovery"],
)
async def test_discovery(connection, args, groups):
    connect, expected_version = connection
    async with connect(*args) as client:
        assert client.protocol_version == expected_version
        discover = client.session.discover_result
        if expected_version == "2026-07-28":
            assert expected_version in discover.supported_versions
        else:
            assert discover is None

        capabilities = client.server_capabilities
        extension = (capabilities.extensions or {}).get(EXTENSION["identifier"])
        if groups:
            assert extension == {"surfaces": groups, "protocolVersion": EXTENSION["protocol_version"]}
        else:
            assert extension is None

        if "--disable-management" in args:
            assert capabilities.tools is None
            assert capabilities.resources is None
            return

        tools = {tool.name: tool for tool in (await client.list_tools()).tools}
        expected_tools = {tool["name"] for tool in FIXTURE["tools"]}
        if "--enable-control" in args:
            assert tools.keys() == expected_tools
            for name in expected_tools - {SEARCH}:
                assert tools[name].meta["requiresApproval"] is True
        else:
            assert tools.keys() == {SEARCH}
        assert tools[SEARCH].annotations.read_only_hint is True
        assert not (tools[SEARCH].meta or {}).get("requiresApproval")
        assert {resource.uri for resource in (await client.list_resources()).resources} == {
            resource["uri"] for resource in FIXTURE["resources"]
        }
        assert {template.uri_template for template in (await client.list_resource_templates()).resource_templates} == {
            template["uri_template"] for template in FIXTURE["resource_templates"]
        }
        assert (await client.read_resource(HEALTH)).contents
        usage = await client.read_resource("apcore://system.usage.summary?period=1h")
        assert json.loads(usage.contents[0].text)["period"] == "1h"
        module = await client.read_resource(f"apcore://system.health.module/{SEARCH}")
        assert json.loads(module.contents[0].text)["module_id"] == SEARCH
        module_usage = await client.read_resource(f"apcore://system.usage.module/{SEARCH}?period=1h")
        usage_data = json.loads(module_usage.contents[0].text)
        assert (usage_data["module_id"], usage_data["period"]) == (SEARCH, "1h")


async def test_resource_acl_ignores_client_identity_claim(connection):
    connect, _ = connection
    async with connect("--advertise-management", "--role", "denied") as client:
        with pytest.raises(MCPError) as error:
            await client.read_resource(HEALTH, meta={"identity": {"id": "reference-reader", "roles": ["reader"]}})
        assert error.value.data == {"code": "ACL_DENIED"}


@pytest.mark.parametrize(
    ("role", "decision", "error_code"),
    [
        ("reader", "allow", "ACL_DENIED"),
        ("operator", "missing", "APPROVAL_DENIED"),
        ("operator", "deny", "APPROVAL_DENIED"),
        ("operator", "allow", None),
    ],
)
@pytest.mark.parametrize("advertisement", [(), ("--advertise-management",)], ids=["ordinary", "advertised"])
async def test_control_governance(connection, role, decision, error_code, advertisement):
    connect, _ = connection
    # The host identity and Core approval verdict govern both discovery modes.
    async with connect(*advertisement, "--enable-control", "--role", role, "--demo-approval", decision) as client:
        result = await client.call_tool(TOGGLE, TOGGLE_INPUT)
        search = await client.call_tool(SEARCH, {})
        if error_code:
            assert result.is_error
            assert json.loads(result.content[0].text) == {"code": error_code}
            assert not search.is_error
        else:
            assert not result.is_error
            assert result.structured_content == {"success": True, "module_id": SEARCH, "enabled": False}
            assert search.is_error
            assert json.loads(search.content[0].text) == {"code": "MODULE_DISABLED"}
