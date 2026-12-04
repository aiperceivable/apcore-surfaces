import { APCoreMCP } from "../../../src/mcp/index.js";
const mcp = new APCoreMCP("tests/mcp/fixtures/stdio-extensions", { async: false });
await mcp.serve({ transport: "stdio" });
