import { once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { Client, StreamableHTTPClientTransport } from "@modelcontextprotocol/client";
import { StdioClientTransport } from "@modelcontextprotocol/client/stdio";
import { Client as LegacyClient } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport as LegacyTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { Executor, Registry, createIdentity, type Context } from "apcore-js";
import { expect, it } from "vitest";
import { reportProgress } from "../../../src/mcp/helpers.js";
import { asyncServe } from "../../../src/mcp/index.js";

it("serves 2026-07-28 and 2025 clients at the same governed HTTP endpoint", async () => {
  const registry = new Registry();
  const caller = createIdentity({ id: "fixture-caller", type: "user", roles: [] });
  const headers = { Authorization: "Bearer fixture-identity" };
  await registry.register("example.echo", {
    description: "Echo an input",
    inputSchema: { type: "object", properties: { text: { type: "string" } }, required: ["text"] },
    outputSchema: { type: "object", properties: { text: { type: "string" } }, required: ["text"] },
    async execute(args: Record<string, unknown>, context: Context) {
      expect(context.identity?.id).toBe(caller.id);
      await reportProgress(context, 1, 1, "echoing");
      return args;
    },
  }, "1.0.0");
  const app = await asyncServe(new Executor({ registry }), {
    name: "revision-test",
    async: false,
    authenticator: { authenticate: (requestHeaders) => requestHeaders.authorization === headers.Authorization ? caller : null },
  });
  const server = createServer(app.handler);
  const modern = new Client({ name: "modern", version: "1" }, { versionNegotiation: { mode: { pin: "2026-07-28" } } });
  const legacy = new LegacyClient({ name: "legacy", version: "1" });
  const modernMethods: string[] = [];
  try {
    server.listen(0, "127.0.0.1");
    await once(server, "listening");
    const endpoint = new URL(`http://127.0.0.1:${(server.address() as AddressInfo).port}/mcp`);
    const anonymous = await fetch(endpoint, { method: "POST" });
    expect(anonymous.status).toBe(401);
    await modern.connect(new StreamableHTTPClientTransport(endpoint, {
      requestInit: { headers },
      fetch: async (input, init) => {
        const body = init?.body;
        if (typeof body === "string") modernMethods.push(JSON.parse(body).method);
        const response = await fetch(input, init);
        expect(response.headers.has("mcp-session-id")).toBe(false);
        return response;
      },
    }));
    expect(modern.getProtocolEra()).toBe("modern");
    expect(modern.getServerVersion()).toMatchObject({ name: "revision-test" });
    expect((await modern.listTools()).tools.map(({ name }) => name)).toEqual(["example.echo"]);
    const progress: Array<string | undefined> = [];
    const result = await modern.callTool({ name: "example.echo", arguments: { text: "现代" } }, {
      onprogress: ({ message }) => { progress.push(message); },
    });
    expect(result.structuredContent).toEqual({ text: "现代" });
    expect(progress).toEqual(["echoing"]);
    expect(modernMethods).not.toContain("initialize");

    await legacy.connect(new LegacyTransport(endpoint, { requestInit: { headers } }));
    expect((await legacy.listTools()).tools.map(({ name }) => name)).toEqual(["example.echo"]);
    expect((await legacy.callTool({ name: "example.echo", arguments: { text: "legacy" } })).structuredContent)
      .toEqual({ text: "legacy" });
  } finally {
    await Promise.all([modern.close(), legacy.close()]);
    await app.close();
    await new Promise<void>((resolve, reject) => server.close(error => error ? reject(error) : resolve()));
  }
});

it("negotiates 2026-07-28 and calls governed tools over stdio", async () => {
  const client = new Client({ name: "modern", version: "1" }, { versionNegotiation: { mode: { pin: "2026-07-28" } } });
  const transport = new StdioClientTransport({
    command: process.execPath,
    args: ["--import", "tsx", "tests/mcp/fixtures/stdio-noise.ts"],
    stderr: "ignore",
  });
  try {
    await client.connect(transport);
    expect(client.getProtocolEra()).toBe("modern");
    expect((await client.listTools()).tools.map(({ name }) => name)).toEqual(["stdio_noise"]);
    expect((await client.callTool({ name: "stdio_noise" })).structuredContent).toEqual({ ok: true });
  } finally {
    await client.close();
  }
});
