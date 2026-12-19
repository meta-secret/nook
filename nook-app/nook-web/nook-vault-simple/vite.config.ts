import releaseRoutes from "../nook-web-shared/config/generated-release-routes.json" with { type: "json" };
import { createHash } from "node:crypto";

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { runnerImport } from "vite";
import type * as VaultWasm from "../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm.js";
import tailwindcss from "@tailwindcss/vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import type { InlineConfig, Plugin, Rolldown, UserConfig } from "vite";
import { defineConfig } from "vitest/config";
import {
  VAULT_WORKSPACE_OUTPUT_ALIASES,
  VAULT_WORKSPACE_SPA_PATHS,
  privateOpenPgp,
  vaultAppAliases,
  vaultSpaPlugin,
  type VaultSpaOptions,
} from "../nook-web-shared/vite-config.ts";

interface CompiledVaultFormatReport {
  readonly vaultCapabilities: ReturnType<
    typeof VaultWasm.simple_release_capabilities
  >;
  readonly vaultSchema: ReturnType<typeof VaultWasm.simple_vault_schema>;
  readonly wasmAsset: string;
  readonly wasmSha256: string;
  readonly vaultFormatLineage: ReturnType<
    typeof VaultWasm.simple_vault_format_lineage
  >;
}

/** The build process reads the format from the same WASM bytes it emits. */
function simpleVaultFormat(): Plugin {
  return {
    name: "simple-vault-format",
    apply: "build",
    enforce: "post",
    async generateBundle(...args) {
      const [, bundle] = args;
      const glue = await this.resolve("$app-wasm");
      if (!glue) throw new Error("Cannot resolve Simple vault WASM package");
      const source = readFileSync(join(dirname(glue.id), "nook_wasm_bg.wasm"));
      const wasmSha256 = createHash("sha256").update(source).digest("hex");
      const asset = Object.values(bundle).find(
        (output) =>
          output.type === "asset" &&
          /^assets\/nook_wasm_bg-[\w-]+\.wasm$/.test(output.fileName) &&
          typeof output.source !== "string" &&
          Buffer.from(output.source).equals(source),
      );
      if (!asset)
        throw new Error(
          "The Simple distribution is missing its compiled vault WASM",
        );
      // Use this build's resolved wasm-bindgen package, including feature-specific glue.
      const runnerOptions: InlineConfig = { configFile: false };
      const { module: wasm } = await runnerImport<typeof VaultWasm>(
        glue.id,
        runnerOptions,
      );
      const initialization: Parameters<typeof wasm.initSync>[0] = {
        module: new WebAssembly.Module(source),
      };
      wasm.initSync(initialization);
      const report: CompiledVaultFormatReport = {
        wasmAsset: asset.fileName,
        wasmSha256,
        vaultFormatLineage: wasm.simple_vault_format_lineage(),
        vaultSchema: wasm.simple_vault_schema(),
        vaultCapabilities: wasm.simple_release_capabilities(),
      };
      const document = JSON.stringify(report) + "\n";
      const shell = bundle["index.html"];
      if (
        shell?.type !== "asset" ||
        typeof shell.source !== "string" ||
        !shell.source.includes("</head>")
      )
        throw new Error("Missing Simple entry document");
      const digest = createHash("sha256").update(document).digest("hex");
      shell.source = shell.source.replace(
        "</head>",
        `<meta name="nook-vault-format" content="${digest}">\n</head>`,
      );
      const formatAsset: Rolldown.EmittedAsset = {
        type: "asset",
        fileName: "simple-vault-format.json",
        source: document,
      };
      this.emitFile(formatAsset);
    },
  };
}

const simpleAppUrl =
  process.env.VITE_SIMPLE_APP_URL?.trim() || "https://simple.nokey.sh";
const siteUrl = process.env.VITE_SITE_URL?.trim() || "https://nokey.sh";

const simpleSpaOptions: VaultSpaOptions = {
  name: "simple-vault-spa",
  spaPaths: [
    ...VAULT_WORKSPACE_SPA_PATHS,
    "/app-logs",
    "/extension-connect",
    "/join",
    "/logs",
    "/privacy",
    "/terms",
  ],
  outputAliases: [
    ...VAULT_WORKSPACE_OUTPUT_ALIASES,
    ...releaseRoutes.map(
      ({ file }) => "releases/" + file.replace(/\.html$/, ""),
    ),
    "app-logs",
    "extension-connect",
    "join",
    "logs",
  ],
};
const simpleSpa = vaultSpaPlugin(simpleSpaOptions);

const simpleViteConfig: UserConfig = {
  base: "./",
  define: {
    "import.meta.env.VITE_SIMPLE_APP_URL": JSON.stringify(simpleAppUrl),
    "import.meta.env.VITE_SITE_URL": JSON.stringify(siteUrl.replace(/\/$/, "")),
  },
  publicDir: new URL("../nook-web-app/public", import.meta.url).pathname,
  plugins: [
    privateOpenPgp,
    tailwindcss(),
    svelte(),
    simpleSpa,
    simpleVaultFormat(),
  ],
  resolve: {
    alias: {
      ...vaultAppAliases(
        new URL(
          "../nook-web-shared/src/vault-app/lib/nook-wasm/nook_wasm",
          import.meta.url,
        ).pathname,
      ),
    },
  },
  server: { fs: { allow: [".."] } },
  // node_modules is a link to the web app's: an own dependency cache keeps
  // this dev server from optimizing into the cache another app's dev
  // server rewrites at the same time, as the isolation suite starts both.
  cacheDir: new URL("./node_modules/.vite-simple", import.meta.url).pathname,
};

export default defineConfig(simpleViteConfig);
