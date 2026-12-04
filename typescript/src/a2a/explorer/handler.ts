import { Router } from "express";
import { readFileSync } from "node:fs";
import type { AgentCard } from "@a2a-js/sdk";

const htmlPath = new URL(
  import.meta.url.endsWith(".ts") ? "../../../../assets/a2a/explorer/index.html" : "./index.html",
  import.meta.url,
);

let cachedHtml: string | null = null;

function getHtml(): string {
  if (!cachedHtml) {
    cachedHtml = readFileSync(htmlPath, "utf-8");
  }
  return cachedHtml;
}

export function createExplorerRouter(
  agentCard: AgentCard,
  options?: {
    registry?: { list(): string[]; getDefinition(id: string): unknown };
    explorerPrefix?: string;
  },
): Router {
  const router = Router();
  const registry = options?.registry;

  router.get("/", (_req, res) => {
    res.type("html").send(getHtml());
  });

  router.get("/agent-card", (req, res) => {
    const data: Record<string, unknown> = { ...agentCard };
    if (options?.explorerPrefix !== undefined) {
      const mount = options.explorerPrefix.replace(/\/+$/, "");
      if (req.baseUrl.toLowerCase().endsWith(mount.toLowerCase())) {
        const appPath = req.baseUrl.slice(0, req.baseUrl.length - mount.length);
        if (!appPath.startsWith("//") && !/[?#\\]/.test(appPath)) data._rpcPath = `${appPath}/`;
      }
    }
    if (registry) {
      const schemas: Record<string, unknown> = {};
      for (const skill of (agentCard.skills ?? []) as Array<{ id?: string }>) {
        const sid = skill.id;
        if (!sid) continue;
        const desc = registry.getDefinition(sid) as { input_schema?: unknown; inputSchema?: unknown } | null;
        const schema = desc?.input_schema ?? desc?.inputSchema;
        if (schema && typeof schema === "object") {
          schemas[sid] = schema;
        }
      }
      if (Object.keys(schemas).length > 0) {
        data._inputSchemas = schemas;
      }
    }
    res.json(data);
  });

  return router;
}
