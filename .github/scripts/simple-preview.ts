import assert from 'node:assert/strict';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import type { PreviewBuild } from './simple-release-build.ts';
import { readObject } from './simple-release-catalog.ts';

const metadataPath = '/release.json';
const diagnosticHeaders = new Set(['age', 'cache-control', 'cf-cache-status', 'cf-ray']);

export function verifyPreviewShell({
  home,
  build,
}: {
  home: string;
  build: PreviewBuild;
}): void {
  assert.ok(
    home.includes(
      '<script type="application/json" id="nook-release-build">' +
        JSON.stringify(build) +
        '</script>',
    ),
    'Wrong Simple preview shell identity',
  );
}

export function finishPreview({
  dist,
  build,
}: {
  dist: string;
  build: PreviewBuild;
}): void {
  assert.deepEqual(readObject(join(dist, 'release.json')), build);
  verifyPreviewShell({
    home: readFileSync(join(dist, 'index.html'), 'utf8'),
    build,
  });

  const file = join(dist, '_headers');
  const headers = readFileSync(file, 'utf8');
  const rule = '\n' + metadataPath + '\n  Cache-Control: no-store\n';
  writeFileSync(file, headers.replace(rule, '') + rule);
}

export function previewRequest(origin: string): Request {
  return new Request(new URL(metadataPath, origin), {
    cache: 'no-store',
    headers: { 'Cache-Control': 'no-cache, no-store' },
    redirect: 'manual',
    signal: AbortSignal.timeout(15000),
  });
}

export function verifyPreviewMetadata({
  build,
  served,
  headers,
}: {
  build: PreviewBuild;
  served: ReturnType<typeof readObject>;
  headers: Headers;
}): void {
  const observed = served.commit;
  const diagnostics = Array.from(headers.entries())
    .filter(([key]) => diagnosticHeaders.has(key))
    .map(([key, value]) => {
      return key + '=' + value.slice(0, 96).replace(/[^a-z0-9 ,=_-]/gi, '_');
    })
    .join(' ');
  const commit =
    typeof observed === 'string' &&
    /^[a-f0-9]{40}$/.test(observed) &&
    observed;
  assert.ok(
    isDeepStrictEqual(served, build),
    `Simple preview metadata mismatch. Expected ${build.commit}, received ${commit || 'invalid commit'}. ${diagnostics}`,
  );
}
