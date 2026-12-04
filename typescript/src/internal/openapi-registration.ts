import type { Registry } from "apcore-js";
import type { HTTPProxyRegistryWriter, ScannedModule } from "../toolkit/index.js";

export const MODULE_ID_SEGMENT = /^[a-z][a-z0-9_]*$/;

export function illegalSegment(moduleId: string): string | null {
  return moduleId.split(".").find((segment) => !MODULE_ID_SEGMENT.test(segment)) ?? null;
}

export function isHttpUrl(url: string): boolean {
  return url.startsWith("http://") || url.startsWith("https://");
}

export function documentServerUrl(document: Record<string, unknown>): string | undefined {
  const { servers } = document;
  const first = Array.isArray(servers) ? servers[0] as { url?: unknown } | undefined : undefined;
  return typeof first?.url === "string" && isHttpUrl(first.url) ? first.url : undefined;
}

export function findRegistryCollisions(modules: readonly ScannedModule[], registry: Pick<Registry, "list">): string[] {
  let ids: string[];
  try {
    ids = registry.list({ visibility: ["public", "hidden"] }) ?? [];
  } catch (error) {
    // Older registries reject the visibility argument. Other lookup failures must abort preflight.
    if (!(error instanceof TypeError)) throw error;
    ids = registry.list() ?? [];
  }
  const existing = new Set(ids);
  return [...new Set(modules.map(({ moduleId }) => moduleId).filter((id) => existing.has(id)))].sort();
}

export async function registerOpenApiModules(
  writer: Pick<HTTPProxyRegistryWriter, "write">,
  modules: readonly ScannedModule[],
  registry: Pick<Registry, "register" | "get">,
): Promise<void> {
  // The Toolkit writer records synchronous writes; Core may finish host validation asynchronously.
  const pending: Promise<void>[] = [];
  const asyncFailures = new Map<string, string>();
  const writes = await writer.write([...modules], {
    register(moduleId, module) {
      pending.push(Promise.resolve(registry.register(moduleId, module)).catch((error: unknown) => {
        asyncFailures.set(moduleId, error instanceof Error ? error.message : String(error));
      }));
    },
  });
  await Promise.all(pending);

  const results = new Map(writes.map((result) => [result.moduleId, result]));
  const failures = modules.flatMap(({ moduleId }) => {
    const result = results.get(moduleId);
    const error = asyncFailures.get(moduleId);
    if (result?.verified && error === undefined && registry.get(moduleId) != null) return [];
    return [`${moduleId}: ${result?.verificationError ?? error ?? "module not registered"}`];
  });
  if (failures.length > 0) {
    throw new Error(`OpenAPI registration incomplete: ${failures.join("; ")}`);
  }
}
