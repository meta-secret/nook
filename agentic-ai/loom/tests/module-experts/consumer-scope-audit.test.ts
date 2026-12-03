import { mkdir, mkdtemp, rm, writeFile } from 'node:fs/promises';
import type { MakeDirectoryOptions, RmOptions } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { expect, test } from 'bun:test';
import { InternalApiConsumerScope } from '../../src/module-experts/consumer-scope-audit.ts';

test('parses bounded JSON and JSONC configs without broad JSON discovery', async () => {
  const fixtureRoot = await mkdtemp(join(tmpdir(), 'loom-json-scope-'));
  const removeOptions: RmOptions = { recursive: true, force: true };
  const fixtureFiles = new Map<string, string>([
    [
      'nook-app/nook-web/example/tsconfig.json',
      '{ /* JSONC */ "compilerOptions": { "paths": { "$app-wasm": ["../nook-wasm/nook_wasm"] } } }\n',
    ],
    [
      'nook-app/nook-web/example/knip.json',
      '{ "project": ["../nook-companion-wasm/nook_companion_wasm"] }\n',
    ],
    [
      'nook-app/nook-web/example/tsconfig.app.json',
      String.raw`{ "compilerOptions": { "paths": { "\u0024app-wasm": ["fixture"] } } }`,
    ],
    [
      'nook-app/nook-web/comment-only/tsconfig.json',
      '{ /* "$app-wasm" */ "compilerOptions": {} }\n',
    ],
    ['nook-app/nook-web/example/config.json', '{ "path": "$app-wasm" }\n'],
    [
      'nook-app/nook-web/example/e2e/tsconfig.json',
      '{ "compilerOptions": { "paths": { "$app-wasm": ["mock"] } } }\n',
    ],
    [
      'nook-app/nook-web/nook-web-research/tsconfig.json',
      '{ "compilerOptions": { "paths": { "$app-wasm": ["research"] } } }\n',
    ],
  ]);
  const directoryOptions: MakeDirectoryOptions = { recursive: true };
  try {
    for (const [path, source] of fixtureFiles) {
      const absolutePath = join(fixtureRoot, path);
      await mkdir(dirname(absolutePath), directoryOptions);
      await writeFile(absolutePath, source, 'utf8');
    }
    expect(
      await InternalApiConsumerScope.discoverInternalApiConsumerPaths(
        fixtureRoot,
      ),
    ).toEqual([
      'nook-app/nook-web/example/knip.json',
      'nook-app/nook-web/example/tsconfig.app.json',
      'nook-app/nook-web/example/tsconfig.json',
    ]);
  } finally {
    await rm(fixtureRoot, removeOptions);
  }
});
