import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { createContext, runInContext } from "node:vm";

const html = readFileSync(new URL("../assets/a2a/explorer/index.html", import.meta.url), "utf8");
const script = /<script>([\s\S]*?)<\/script>/.exec(html)?.[1];
assert.ok(script);

function loadExplorer(stream) {
  const requests = [];
  const elements = new Map();
  const getElementById = id => {
    if (!elements.has(id)) {
      elements.set(id, { value: "", addEventListener() {}, children: [], querySelector() { return null; },
        appendChild(child) { this.children.push(child); } });
    }
    return elements.get(id);
  };
  const context = createContext({
    URL,
    TextDecoder,
    console,
    window: { location: new URL("https://agent.example/nested/explorer/") },
    document: { getElementById, addEventListener() {}, createElement: () => ({}) },
    fetch(resource) {
      requests.push(resource);
      if (stream && requests.length > 1) return Promise.resolve({ ok: true, body: stream });
      return new Promise(() => {});
    },
  });
  runInContext(script, context);
  return { context, getElementById, requests };
}

test("uses the mounted card route and keeps requests on the agent's origin", () => {
  const { context, requests } = loadExplorer();
  assert.deepEqual(requests, ["/nested/explorer/agent-card"]);
  assert.equal(context.resolveRpcEndpoint({ supportedInterfaces: [
    { protocolBinding: "JSONRPC", url: "/nested/rpc" },
  ] }), "https://agent.example/nested/rpc");
  assert.equal(context.resolveRpcEndpoint({ _rpcPath: "/nested/", url: "http://localhost:8000" }),
    "https://agent.example/nested/");
  assert.equal(context.resolveRpcEndpoint({ _rpcPath: "//other.example/rpc", url: "/nested/rpc" }),
    "https://agent.example/nested/rpc");
  for (const url of ["https://other.example/rpc", "javascript:void(0)", "https://user:pass@agent.example/"]) {
    assert.equal(context.resolveRpcEndpoint({ url }), "https://agent.example/");
  }
});

test("reads complete SSE events incrementally over mixed newline and UTF-8 chunk boundaries", async () => {
  const encoder = new TextEncoder();
  const wire = encoder.encode(": ping\r\n\r\nevent: status\r\ndata: {\"text\":\r\ndata: \"测试\"}\r\n\r\nevent: artifact\ndata: {\"id\":1}\n\ndata: last\r\r");
  let position = 0;
  const { context, getElementById } = loadExplorer({ getReader: () => ({
    async read() {
      if (position === wire.length) return { done: true };
      return { done: false, value: wire.slice(position, ++position) };
    },
    releaseLock() {},
  }) });
  getElementById("message-input").value = "check stream";
  const events = [];
  context.appendSSEEvent = (event, data) => events.push([event, data]);
  await context.streamMessage();
  assert.deepEqual(events, [
    ["status", '{"text":\n"测试"}'],
    ["artifact", '{"id":1}'],
    ["message", "last"],
  ]);
});

test("uses the token in requests and only a placeholder in copied curl", () => {
  const { context, getElementById } = loadExplorer();
  const input = getElementById("auth-token");
  input.value = "example-private-token";
  context.updateAuthStatus();
  assert.equal(context.getAuthHeaders().Authorization, "Bearer example-private-token");
  const curl = context.buildCurlCommand({ method: "message/send" });
  assert.match(curl, /Bearer YOUR_TOKEN/);
  assert.doesNotMatch(curl, /example-private-token/);
  assert.equal(loadExplorer().getElementById("auth-token").value, "");
});

test("renders both nested and legacy stream status updates", () => {
  for (const event of [
    { result: { statusUpdate: { taskId: "task-1", status: { state: "TASK_STATE_COMPLETED" } } } },
    { id: "task-1", status: { state: "TASK_STATE_COMPLETED" } },
  ]) {
    const { context, getElementById } = loadExplorer();
    context.appendSSEEvent("status", JSON.stringify(event));
    assert.equal(getElementById("task-id-input").value, "task-1");
    assert.match(getElementById("sse-events").children[0].innerHTML, /COMPLETED/i);
  }
});
