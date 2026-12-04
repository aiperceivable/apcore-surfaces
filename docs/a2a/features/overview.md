---
description: "Index of A2A surface feature specs: feature map, priorities, and dependency graph across adapters, storage, server-core, streaming, auth, client, public-api, cli, explorer, and ops."
---

# Feature Map

> Implementation map of the A2A adapter: components, priorities, and dependencies.

!!! tip "Looking for usage instead?"
    Start with the [A2A quickstart](../getting-started.md). This page and the feature
    specs below are for people changing the adapter, not for people using it.

## Feature Map

| Feature | Priority | Depends On | Description |
|---------|----------|------------|-------------|
| [adapters](adapters.md) | P0 | None (foundation) | Pure-logic converters: AgentCardBuilder, SkillMapper, SchemaConverter, ErrorMapper, PartConverter |
| [storage](storage.md) | P0 | None | Pluggable task persistence — TaskStore protocol + InMemoryTaskStore |
| [server-core](server-core.md) | P0 | adapters, storage | Core server: A2AServerFactory, ExecutionRouter, TaskManager, TransportManager |
| [streaming](streaming.md) | P0 | server-core | SSE streaming for `message/stream` and `tasks/resubscribe` |
| [push-notifications](push-notifications.md) | P1 | storage, server-core | Webhook-based async delivery of task state changes |
| [auth](auth.md) | P1 | None (standalone) | JWT/Bearer authentication middleware |
| [client](client.md) | P0 | None (standalone) | HTTP client: A2AClient + AgentCardFetcher |
| [public-api](public-api.md) | P0 | All above | Top-level entry: `serve()`, `async_serve()`, re-exports |
| [cli](cli.md) | P1 | public-api | CLI entry point for launching A2A servers |
| [explorer](explorer.md) | P2 | server-core | Browser-based interactive UI for testing agents |
| [ops](ops.md) | P2 | server-core | Health, metrics, and dynamic module registration |
| [openapi-backend](openapi-backend.md) | P1 | public-api, adapters | Fourth backend source — an OpenAPI 3.0/3.1 document becomes A2A Skills, proxied over HTTP |

## Dependency Graph

```
adapters ─┐
           ├─→ server-core ─┬─→ streaming ──────┐
storage ──┘                 ├─→ push-notifications│
                            ├─→ explorer          ├─→ public-api ─→ cli
                            ├─→ ops               │
auth ───────────────────────┘                     │
client ───────────────────────────────────────────┘
```

## Related Documents

- [Getting Started](../getting-started.md) — Installation & usage guide
- [Product Requirements (PRD)](../spec/prd.md)
- [Technical Design](../spec/tech-design.md)
- [Software Requirements (SRS)](../spec/srs.md)
- [Test Plan](../spec/test-plan.md)
