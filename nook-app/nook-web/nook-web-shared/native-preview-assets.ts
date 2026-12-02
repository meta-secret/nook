import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join, resolve } from "node:path";
import { gzipSync } from "node:zlib";
import type { PreviewServer } from "vite";
import { immutableAssetCacheControl } from "./src/vault-app/security-headers.ts";

type EncodedWasm = {
  readonly body: Buffer;
  readonly etag: string;
  readonly lastModified: string;
};

function acceptsGzip(acceptEncoding: string): boolean {
  let wildcard = false;
  for (const token of acceptEncoding.split(",")) {
    const match =
      /^\s*(gzip|\*)\s*(?:;\s*q\s*=\s*(0(?:\.\d{0,3})?|1(?:\.0{0,3})?))?\s*$/i.exec(
        token,
      );
    if (!match) continue;
    const [, coding, quality = "1"] = match;
    const acceptable = Number(quality) > 0;
    if (coding.toLowerCase() === "gzip") return acceptable;
    wildcard = acceptable;
  }
  return wildcard;
}

/** Serve the published asset bytes efficiently on the native Edge test runner.
 * Each browser profile still owns its own cache, credentials and vault. */
export function installNativePreviewAssets(server: PreviewServer): void {
  if (process.env.NOOK_NATIVE_PREVIEW_ASSETS !== "1") return;

  const root = resolve(server.config.root, server.config.build.outDir);
  const base = new URL(server.config.base, "http://localhost").pathname.replace(
    /\/$/,
    "",
  );
  const assets = new Set<string>();
  const compressed = new Map<string, EncodedWasm>();
  for (const mount of [
    "assets",
    "simple/assets",
    "sentinel/assets",
    "site/assets",
  ]) {
    const directory = join(root, mount);
    if (!existsSync(directory)) continue;
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
      if (
        !entry.isFile() ||
        !/-[a-zA-Z0-9_-]{8}\.(?:wasm|js|css)$/.test(entry.name)
      )
        continue;
      const route = `${base}/${mount}/${entry.name}`;
      assets.add(route);
      if (!entry.name.endsWith(".wasm")) continue;
      const file = join(directory, entry.name);
      const stat = statSync(file);
      compressed.set(route, {
        body: gzipSync(readFileSync(file), { level: 4 }),
        // Use Vite's weak validator for the same underlying artifact.
        etag: `W/"${stat.size}-${stat.mtime.getTime()}"`,
        lastModified: stat.mtime.toUTCString(),
      });
    }
  }

  server.middlewares.use((request, response, next) => {
    const [route = ""] = (request.url || "").split("?", 1);
    if (
      (request.method !== "GET" && request.method !== "HEAD") ||
      !assets.has(route)
    ) {
      next();
      return;
    }
    response.setHeader("Cache-Control", immutableAssetCacheControl);
    const wasm = compressed.get(route);
    if (!wasm) {
      next();
      return;
    }
    response.appendHeader("Vary", "Accept-Encoding");
    // Let Vite handle byte ranges and revalidation of the original asset.
    if (
      request.headers.range ||
      request.headers["if-none-match"] ||
      !acceptsGzip(request.headers["accept-encoding"] || "")
    ) {
      next();
      return;
    }
    response.setHeader("Content-Type", "application/wasm");
    response.setHeader("Content-Encoding", "gzip");
    response.setHeader("Content-Length", wasm.body.length);
    response.setHeader("ETag", wasm.etag);
    response.setHeader("Last-Modified", wasm.lastModified);
    if (request.method === "HEAD") response.end();
    else response.end(wasm.body);
  });
}
