import { mergeConfig, type UserConfig } from "vite";
import simple from "./vite.config.ts";
import { vaultAppAliases } from "../nook-web-shared/vite-config.ts";

/** The baseline release fixture differs from Simple only in its compiled Rust format. */
const baselineFormatFixture: UserConfig = {
  resolve: {
    alias: vaultAppAliases(
      new URL(
        "../nook-web-shared/src/vault-app/lib/nook-wasm-next/nook_wasm",
        import.meta.url,
      ).pathname,
    ),
  },
  cacheDir: new URL("./node_modules/.vite-simple-baseline", import.meta.url)
    .pathname,
};
export default mergeConfig(simple, baselineFormatFixture);
