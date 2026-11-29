"""Verify reuse of an identity-bound media store through the Python Beta pilots.

With compatible apcore, apcore-mcp, and apcore-a2a installed, run
`python scripts/verify-media-pilots.py`. The A2A URL is fixture metadata;
both protocol requests run in process and the URL is never fetched.
"""

import asyncio
import base64
import time
from collections.abc import AsyncIterator
from contextlib import asynccontextmanager
from typing import Annotated, Any

import httpx
from apcore import ACL, ACLRule, APCore, Identity
from apcore_a2a import A2AServerFactory, ArtifactLinkPolicy, HostedArtifact
from apcore_mcp import APCoreMCP, MCPArtifactStore
from apcore_mcp.artifacts import ARTIFACT_URI_PREFIX
from mcp.client.session import ClientSession
from mcp.client.streamable_http import streamable_http_client
from mcp.shared.exceptions import McpError
from mcp.types import BlobResourceContents, ResourceLink
from pydantic import BaseModel, Field
from starlette.types import ASGIApp

MODULE_ID = "media.preview"
HOST = "downloads.example.test"
PAYLOAD = b"an authorized preview\n"
FILENAME = "preview.txt"
MEDIA_TYPE = "text/plain"
OWNER = Identity("viewer", "agent", issuer="fixture-issuer", scopes=("render",))
FOREIGN = Identity("viewer", "agent", issuer="other-issuer", scopes=("render",))


class Authenticator:
    def authenticate(self, headers: dict[str, str]) -> Identity | None:
        return {"Bearer owner": OWNER, "Bearer foreign": FOREIGN}.get(
            headers.get("authorization", "")
        )

    def security_schemes(self) -> dict[str, dict[str, str]]:
        return {"bearer": {"type": "http", "scheme": "bearer"}}


class Preview(BaseModel):
    artifact: Annotated[
        str, Field(json_schema_extra={"x-mcp-artifact": True, "x-a2a-artifact": True})
    ]


@asynccontextmanager
async def mcp_session(app: ASGIApp, credential: str) -> AsyncIterator[ClientSession]:
    async with (
        httpx.AsyncClient(
            transport=httpx.ASGITransport(app=app),
            headers={"Authorization": f"Bearer {credential}"},
        ) as http_client,
        streamable_http_client(
            "http://localhost/mcp/", http_client=http_client, terminate_on_close=False
        ) as (
            read,
            write,
            _,
        ),
        ClientSession(read, write) as session,
    ):
        await session.initialize()
        yield session


async def check_mcp(mcp: APCoreMCP, artifact_id: str) -> None:
    async with mcp.async_serve() as app:
        async with mcp_session(app, "owner") as session:
            result = await session.call_tool(MODULE_ID, {})
            assert not result.isError and result.structuredContent == {
                "artifact": artifact_id
            }
            (link,) = (
                part for part in result.content if isinstance(part, ResourceLink)
            )
            assert (
                link.name == FILENAME
                and link.mimeType == MEDIA_TYPE
                and link.size == len(PAYLOAD)
            )
            (resource,) = (await session.read_resource(link.uri)).contents
            assert isinstance(resource, BlobResourceContents)
            assert (
                resource.mimeType == MEDIA_TYPE
                and base64.b64decode(resource.blob) == PAYLOAD
            )
        async with mcp_session(app, "foreign") as session:
            result = await session.call_tool(MODULE_ID, {})
            assert not result.isError and result.structuredContent == {
                "artifact": artifact_id
            }
            assert not any(isinstance(part, ResourceLink) for part in result.content)
            try:
                await session.read_resource(link.uri)
            except McpError as error:
                assert "Artifact not found" in error.error.message
            else:
                raise AssertionError("The foreign authority read the MCP resource")


async def a2a_parts(client: httpx.AsyncClient, credential: str) -> list[dict[str, Any]]:
    response = await client.post(
        "/",
        headers={"Authorization": f"Bearer {credential}", "A2A-Version": "1.0"},
        json={
            "jsonrpc": "2.0",
            "id": 1,
            "method": "SendMessage",
            "params": {
                "message": {
                    "messageId": "request",
                    "role": "ROLE_USER",
                    "parts": [{"text": "{}"}],
                    "metadata": {"skillId": MODULE_ID},
                }
            },
        },
    )
    response.raise_for_status()
    body = response.json()
    assert "result" in body, body
    return body["result"]["task"]["artifacts"][0]["parts"]


async def main() -> None:
    auth = Authenticator()
    ttl = 60
    expires_at = time.time() + ttl
    store = MCPArtifactStore(max_bytes=1024, ttl_seconds=ttl)
    artifact_id = store.put(PAYLOAD, name=FILENAME, mime_type=MEDIA_TYPE, owner=OWNER)
    url = f"https://{HOST}/previews/{artifact_id}"
    resolved: list[tuple[str, Identity]] = []

    async def resolve(opaque_id: str, identity: Identity) -> HostedArtifact | None:
        resolved.append((opaque_id, identity))
        artifact = store.read_uri(ARTIFACT_URI_PREFIX + opaque_id, identity)
        if artifact is None:
            return None
        return HostedArtifact(
            url, artifact.name, artifact.mime_type, len(artifact.content), expires_at
        )

    core = APCore()
    core.executor.set_acl(
        ACL(
            [
                ACLRule(
                    callers=["@external"],
                    targets=[MODULE_ID],
                    effect="allow",
                    conditions={"scopes": ["render"]},
                ),
                # Advertise the capability publicly. The store still requires the bound authority.
                ACLRule(callers=["@external"], targets=[MODULE_ID], effect="allow"),
            ],
            default_effect="deny",
        )
    )

    @core.module(MODULE_ID, description="Return an authorized preview", tags=["media"])
    def preview() -> Preview:
        return Preview(artifact=artifact_id)

    try:
        async with asyncio.timeout(15):
            mcp = APCoreMCP(
                core.executor,
                authenticator=auth,
                artifact_store=store,
                async_tasks=False,
            )
            await check_mcp(mcp, artifact_id)
            a2a, _ = A2AServerFactory().create(
                core.registry,
                core.executor,
                name="Media fixture",
                description="Local fixture",
                version="1",
                url="https://agent.example.test",
                auth=auth,
                artifact_links=ArtifactLinkPolicy(resolve, {HOST}, max_bytes=1024),
            )
            async with (
                a2a.router.lifespan_context(a2a),
                httpx.AsyncClient(
                    transport=httpx.ASGITransport(app=a2a), base_url="http://localhost"
                ) as client,
            ):
                data = {"data": {"artifact": artifact_id}}
                assert await a2a_parts(client, "owner") == [
                    data,
                    {"url": url, "filename": FILENAME, "mediaType": MEDIA_TYPE},
                ]
                assert await a2a_parts(client, "foreign") == [data]
            assert resolved == [(artifact_id, OWNER), (artifact_id, FOREIGN)]
    finally:
        await core.shutdown()
    print(
        "MCP read the authorized bytes and A2A emitted an authorized link from one identity-bound store."
    )


if __name__ == "__main__":
    asyncio.run(main())
