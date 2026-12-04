import { ProtocolError, Server as ModernMcpServer, type HandlerResultTypeMap, type InputRequiredResult } from "@modelcontextprotocol/server";
import type { Server } from "@modelcontextprotocol/sdk/server/index.js";
import type { AnyObjectSchema, SchemaOutput } from "@modelcontextprotocol/sdk/server/zod-compat.js";
import type { RequestHandlerExtra } from "@modelcontextprotocol/sdk/shared/protocol.js";
import {
  McpError,
  type ServerNotification,
  type ServerRequest,
  type ServerResult,
} from "@modelcontextprotocol/sdk/types.js";
import { runStdioWork } from "./stdio-output.js";
import { legacyInputResultSchema, type MultiRoundWireContext } from "./multi-round.js";

export type ApplicationServer = Server | ModernMcpServer;

type LegacyExtra = RequestHandlerExtra<ServerRequest, ServerNotification>;
export type HandlerExtra = Partial<Pick<LegacyExtra, "_meta" | "requestInfo" | "sendNotification" | "sessionId" | "signal">> & {
  protocolVersion?: string;
  sendRequest?: (request: Record<string, unknown>, resultSchema: unknown) => Promise<unknown>;
} & MultiRoundWireContext;

type ApplicationMethod = "tools/list" | "tools/call" | "resources/list" | "resources/templates/list" | "resources/read";

/** Bind the same application operation to either generation of the wire SDK. */
export function registerApplicationHandler<Schema extends AnyObjectSchema>(
  server: ApplicationServer,
  method: ApplicationMethod,
  schema: Schema,
  handler: (request: SchemaOutput<Schema>, extra: HandlerExtra) => ServerResult | InputRequiredResult | Promise<ServerResult | InputRequiredResult>,
): void {
  if (!(server instanceof ModernMcpServer)) {
    server.setRequestHandler(schema, async (request, extra) => await handler(request, {
      ...extra,
      sendRequest: extra?.sendRequest as HandlerExtra["sendRequest"],
      fulfillLegacyInput: async (input, timeout) => {
        if (typeof extra?.sendRequest !== "function") throw new McpError(-32021, "Client input is unavailable on this transport");
        return extra.sendRequest(input, legacyInputResultSchema(input), { signal: extra.signal, timeout });
      },
    }) as ServerResult);
    return;
  }
  server.setRequestHandler(method, (request, { mcpReq, sessionId }) => runStdioWork(server, async () => {
    try {
      const protocolVersion = server.getNegotiatedProtocolVersion() ?? "2026-07-28";
      const elicitation = server.getClientCapabilities()?.elicitation;
      const acceptsLegacyForms = protocolVersion < "2026-07-28" && elicitation !== undefined &&
        (elicitation.form !== undefined || elicitation.url === undefined);
      const extra: HandlerExtra = {
        _meta: mcpReq._meta,
        protocolVersion,
        sendNotification: notification => mcpReq.notify(notification),
        sendRequest: acceptsLegacyForms ? (request) => {
          if (request.method !== "elicitation/create") throw new Error("Unsupported legacy client request");
          return mcpReq.elicitInput(request.params as Parameters<typeof mcpReq.elicitInput>[0]);
        } : undefined,
        sessionId,
        signal: mcpReq.signal,
        requestState: mcpReq.requestState<string>(),
        inputResponses: mcpReq.inputResponses,
        droppedInputResponseKeys: mcpReq.droppedInputResponseKeys,
      };
      // The v2 SDK has already validated the request and will validate the result.
      // The shared callbacks use the DTO shape retained from the v1 public factory.
      return await handler(request as SchemaOutput<Schema>, extra) as HandlerResultTypeMap[ApplicationMethod];
    } catch (error) {
      if (error instanceof McpError) throw new ProtocolError(error.code, error.message, error.data);
      throw error;
    }
  }));
}
