import { execFileSync } from "node:child_process";
import {
  existsSync,
  mkdirSync,
  readdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { join, resolve } from "node:path";
import { originalBaseline, readObject } from "./simple-release-catalog.ts";
import { releaseBaseTag } from "./simple-release-build.ts";
import { stagePublishedReaders } from "./simple-release-nonproduction.ts";

// Vite serves only this public directory for the host-native development app.
const directory = resolve(".nook/unified-development/public");
const assets = resolve("nook-app/nook-web/nook-web-app/public");
const baseline = resolve("infra/release-history/development/v3.0.1");
mkdirSync(directory, { recursive: true });
for (const name of readdirSync(assets)) {
  const destination = join(directory, name);
  if (!existsSync(destination)) symlinkSync(join(assets, name), destination);
}
const sha = execFileSync("git", ["rev-parse", "--verify", "HEAD"], {
  encoding: "utf8",
}).trim();
const identity = {
  channel: "development",
  commit: sha,
  baseTag: releaseBaseTag(sha),
};
writeFileSync(join(directory, "release.json"), JSON.stringify(identity) + "\n");
execFileSync(
  "task",
  [
    "--taskfile",
    "infra/release-history/Taskfile.yml",
    "restore",
    "BASELINE_DIR=" + baseline,
    "TARGET_DIR=" + join(directory, "simple"),
    "EXTENSION_ASSET=embedded",
  ],
  { stdio: "inherit" },
);
try {
  await stagePublishedReaders(
    directory,
    originalBaseline(
      readObject(join(baseline, "source.json")),
      join(baseline, "site.sha256"),
    ),
  );
} catch (error) {
  // Offline extension work remains possible; never present a partial catalog as current.
  rmSync(join(directory, "releases/index.json"), { force: true });
  console.warn("Simple release catalog unavailable:", error);
}
