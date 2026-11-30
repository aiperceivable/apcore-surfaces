import { ACL, Executor, Identity, Middleware, Registry, STREAMING_MARKER } from "apcore-js";
import { Type } from "@sinclair/typebox";
import request from "supertest";
import { describe, expect, it, vi } from "vitest";
import { ArtifactLinkPolicy, asyncServe, type HostedArtifact } from "../../src/index.js";
import type { AsyncServeOptions } from "../../src/serve.js";

const skill = "test.download";
const host = "downloads.example.test";
const url = `https://${host}/file?token=example`;
const artifact = (): HostedArtifact => ({
  url, filename: "report.txt", mediaType: "text/plain", sizeBytes: 4, expiresAt: Date.now() / 1000 + 30,
});
const auth = {
  authenticate: (headers: Record<string, string>) => headers.authorization === "Bearer alice"
    ? new Identity("alice", "user", [], { claims: { authorized: true } }) : null,
  securitySchemes: () => ({ bearer: { type: "http", scheme: "bearer" } }),
};
const output = { primary: "initial", duplicate: "initial", sensitive: "private" };
const outputSchema = () => Type.Object({
  primary: Type.String({ minLength: 4, "x-a2a-artifact": true }),
  duplicate: Type.String({ "x-a2a-artifact": true }),
  sensitive: Type.String({ "x-a2a-artifact": true, "x-sensitive": true }),
});

function downloadModule() {
  return {
    description: "Download a report",
    inputSchema: Type.Object({}),
    outputSchema: outputSchema(),
    execute: () => ({ ...output }),
  };
}

async function send(executor: Executor, options: AsyncServeOptions) {
  const app = await asyncServe(executor, options);
  const response = await request(app).post("/").set("A2A-Version", "1.0")
    .set("Authorization", "Bearer alice").send({
      jsonrpc: "2.0", id: 1, method: "SendMessage", params: { message: {
        messageId: "download", role: "ROLE_USER", parts: [{ data: {} }], metadata: { skillId: skill },
      } },
    });
  expect(response.status).toEqual(200);
  return response.body.result?.task;
}

describe("hosted artifact links", () => {
  it("uses authenticated identity and final validated output, deduplicates and preserves structured data", async () => {
    const registry = new Registry();
    await registry.register(skill, downloadModule());
    class FinalOutput extends Middleware {
      override async after(_id: string, _input: unknown, result: Record<string, unknown>, context: { identity: Identity }) {
        (context.identity.getAttr("claims") as { authorized: boolean }).authorized = false;
        return { ...result, primary: "final", duplicate: "final" };
      }
    }
    const executor = new Executor({ registry }).use(new FinalOutput());
    const resolve = vi.fn(async (_id: string, identity: Identity) => {
      expect(identity.getAttr("claims")).toEqual({ authorized: true });
      return artifact();
    });
    const task = await send(executor, { auth, artifactLinks: new ArtifactLinkPolicy(resolve, [host.toUpperCase()]) });
    expect(task.status.state).toEqual("TASK_STATE_COMPLETED");
    expect(task.artifacts[0].parts).toEqual([
      { data: { ...output, primary: "final", duplicate: "final" } },
      { url, filename: "report.txt", mediaType: "text/plain" },
    ]);
    expect(resolve).toHaveBeenCalledExactlyOnceWith("final", expect.objectContaining({ id: "alice" }));
  });

  it("keeps using a plain JSON annotation after Core compiles the schema on the first invocation", async () => {
    const registry = new Registry();
    await registry.register(skill, {
      ...downloadModule(),
      outputSchema: {
        type: "object",
        properties: { primary: { type: "string", enum: ["initial"], "x-a2a-artifact": true } },
        required: ["primary"],
      },
    });
    const executor = new Executor({ registry });
    const resolve = vi.fn(async () => artifact());
    const artifactLinks = new ArtifactLinkPolicy(resolve, [host]);
    const noPolicy = await send(executor, { auth });
    expect(noPolicy.artifacts[0].parts).toEqual([{ data: output }]);
    const task = await send(executor, { auth, artifactLinks });
    expect(task.artifacts[0].parts).toEqual([{ data: output }, { url, filename: "report.txt", mediaType: "text/plain" }]);
    expect(resolve).toHaveBeenCalledTimes(1);
  });

  it("withholds links for invalid replacements and recovered execution failures", async () => {
    const registry = new Registry();
    const resolve = vi.fn(async () => artifact());
    const artifactLinks = new ArtifactLinkPolicy(resolve, [host]);
    await registry.register(skill, downloadModule());
    class InvalidFinal extends Middleware {
      override after() { return { ...output, primary: "x" }; }
    }
    const invalid = await send(new Executor({ registry }).use(new InvalidFinal()), { auth, artifactLinks });
    expect(invalid.status.state).toEqual("TASK_STATE_COMPLETED");
    expect(invalid.artifacts[0].parts).toEqual([{ data: { ...output, primary: "x" } }]);

    await registry.unregister(skill);
    await registry.register(skill, { ...downloadModule(), execute() { throw new Error("module failure"); } });
    class Recover extends Middleware {
      override onError() { return { ...output }; }
    }
    const recovered = await send(new Executor({ registry }).use(new Recover()), { auth, artifactLinks });
    expect(recovered.status.state).toEqual("TASK_STATE_COMPLETED");
    expect(recovered.artifacts[0].parts).toEqual([{ data: output }]);
    expect(resolve).not.toHaveBeenCalled();
  });

  it("keeps outputs whose declarations can also apply sensitive annotations as data only", async () => {
    const registry = new Registry();
    await registry.register(skill, {
      ...downloadModule(),
      outputSchema: {
        type: "object",
        properties: { primary: { type: "string", "x-a2a-artifact": true } },
        allOf: [{ properties: { primary: { "x-sensitive": true } } }],
      },
    });
    const resolve = vi.fn(async () => artifact());
    const task = await send(new Executor({ registry }), { auth, artifactLinks: new ArtifactLinkPolicy(resolve, [host]) });
    expect(task.status.state).toEqual("TASK_STATE_COMPLETED");
    expect(task.artifacts[0].parts).toEqual([{ data: output }]);
    expect(resolve).not.toHaveBeenCalled();
  });

  it("leaves a successful result intact if the resolver stalls beyond the host deadline", async () => {
    const registry = new Registry();
    await registry.register(skill, downloadModule());
    const resolve = vi.fn(() => new Promise<HostedArtifact>(() => undefined));
    const task = await send(new Executor({ registry }), {
      auth, artifactLinks: new ArtifactLinkPolicy(resolve, [host]), executionTimeout: 0.15,
    });
    expect(task.status.state).toEqual("TASK_STATE_COMPLETED");
    expect(task.artifacts[0].parts).toEqual([{ data: output }]);
    expect(resolve).toHaveBeenCalledTimes(1);
  });

  it.each([
    {}, { url: `http://${host}/file` }, { url: `https://${host}.other.test/file` },
    { url: `https://user@${host}/file` }, { url: `https://${host}:444/file` },
    { url: `https://${host}/file#fragment` }, { url: `https://${host}\\@other.test/file` },
    { expiresAt: 1 }, { expiresAt: Infinity }, { sizeBytes: 9 }, { sizeBytes: -1 },
    { filename: "../file" }, { mediaType: "text/plain; charset=utf-8" },
  ])("omits unsafe metadata and treats resolver failures as optional (%j)", async (override) => {
    const registry = new Registry();
    await registry.register(skill, downloadModule());
    const resolve = vi.fn(async () => {
      if (!Object.keys(override).length) throw new Error("private resolver error");
      return { ...artifact(), ...override };
    });
    const task = await send(new Executor({ registry }), { auth, artifactLinks: new ArtifactLinkPolicy(resolve, [host], { maxBytes: 8 }) });
    expect(task.status.state).toEqual("TASK_STATE_COMPLETED");
    expect(task.artifacts[0].parts).toEqual([{ data: output }]);
    expect(resolve).toHaveBeenCalledTimes(1);
  });

  it("does not resolve anonymous, streaming, ACL-denied or approval-denied calls", async () => {
    const resolve = vi.fn(async () => artifact());
    const artifactLinks = new ArtifactLinkPolicy(resolve, [host]);
    const registry = new Registry();
    await registry.register(skill, downloadModule());
    const anonymous = await send(new Executor({ registry }), { artifactLinks });
    expect(anonymous.artifacts[0].parts).toEqual([{ data: output }]);

    const denied = await send(new Executor({ registry, acl: new ACL([], "deny") }), { auth, artifactLinks });
    expect(denied.status.state).toEqual("TASK_STATE_REJECTED");
    expect(denied.artifacts ?? []).toEqual([]);

    await registry.unregister(skill);
    await registry.register(skill, { ...downloadModule(), annotations: { requiresApproval: true } });
    const approval = await send(new Executor({ registry }), { auth, artifactLinks });
    expect(approval.status.state).toEqual("TASK_STATE_REJECTED");
    expect(approval.artifacts ?? []).toEqual([]);

    await registry.unregister(skill);
    await registry.register(skill, {
      ...downloadModule(), [STREAMING_MARKER]: true,
      async *stream() { yield output; },
    });
    const streamed = await send(new Executor({ registry }), { auth, artifactLinks });
    expect(streamed.artifacts[0].parts).toEqual([{ data: output }]);
    expect(resolve).not.toHaveBeenCalled();
  });

  it("withholds resolver output if the trusted module instance is re-registered", async () => {
    const registry = new Registry();
    const module = downloadModule();
    await registry.register(skill, module);
    const resolve = vi.fn(async () => {
      await registry.unregister(skill);
      await registry.register(skill, module);
      return artifact();
    });
    const task = await send(new Executor({ registry }), { auth, artifactLinks: new ArtifactLinkPolicy(resolve, [host]) });
    expect(task.status.state).toEqual("TASK_STATE_COMPLETED");
    expect(task.artifacts[0].parts).toEqual([{ data: output }]);
    expect(resolve).toHaveBeenCalledTimes(1);
  });
});
