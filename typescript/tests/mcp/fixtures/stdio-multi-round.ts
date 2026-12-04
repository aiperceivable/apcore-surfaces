import { inputRequired } from "@modelcontextprotocol/server";
import { Executor, Registry } from "apcore-js";
import { serve } from "../../../src/mcp/index.js";

const registry = new Registry();
await registry.register("example.echo", {
  description: "Echo a word",
  inputSchema: { type: "object", properties: { text: { type: "string" } }, required: ["text"] },
  outputSchema: { type: "object", properties: { text: { type: "string" } }, required: ["text"] },
  execute: async (params: Record<string, unknown>) => params,
}, "1.0.0");
await serve(new Executor({ registry }), { transport: "stdio", async: false,
  multiRound: { tools: { "example.echo": ({ round, inputResponses }) => round === 0
    ? { type: "input_required", inputRequests: { answer: inputRequired.elicit({
      message: "Enter a word",
      requestedSchema: { type: "object", properties: { word: { type: "string" } }, required: ["word"] },
    }) } }
    : { type: "complete", arguments: { text: (inputResponses.answer as { content: { word: string } }).content.word } },
  } },
});
