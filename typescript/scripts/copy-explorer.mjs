import { copyFile } from "node:fs/promises";

await copyFile(
  new URL("../../assets/a2a/explorer/index.html", import.meta.url),
  new URL("../dist/a2a/explorer/index.html", import.meta.url),
);
