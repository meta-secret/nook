import {
  previewRequest,
  verifyPreviewMetadata,
  verifyPreviewShell,
} from './simple-preview.ts';
import { type PreviewBuild, releaseBaseTag } from './simple-release-build.ts';
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import {
  catalogEntry,
  formatLineage,
  historicalReader,
  list,
  object,
  readObject,
} from './simple-release-catalog.ts';

async function get(
  origin: string,
  path: string,
  expected = 200,
): Promise<Response> {
  const response = await fetch(new URL(path, origin), {
    redirect: 'manual',
    signal: AbortSignal.timeout(15000),
  });
  assert.equal(
    response.status,
    expected,
    `${path} returned HTTP ${response.status}`,
  );
  return response;
}

export async function verifySimplePreview(
  origin: string,
  sha: string,
  preview: string,
): Promise<void> {
  const manifest = readFileSync(
    'infra/release-history/v3.0.1/site.sha256',
    'utf8',
  );
  const hashes = new Map(
    manifest
      .trimEnd()
      .split('\n')
      .map((line) => [line.slice(66), line.slice(0, 64)]),
  );
  const catalog = object(
    await (await get(origin, '/releases/index.json')).json(),
  );
  const entries = list(catalog.releases).map(catalogEntry);
  const baseline = entries.find((entry) => entry.tag === 'v3.0.1');
  assert.ok(baseline, 'Missing v3.0.1 in preview catalog');
  assert.equal(baseline.path, '/simple/');
  const original = readObject('infra/release-history/v3.0.1/format.json');
  assert.deepEqual(baseline.vaultFormatLineage, original.vaultFormatLineage);
  assert.equal(baseline.releasedAt, original.releasedAt);
  assert.equal(
    baseline.sourceSha256,
    createHash('sha256').update(manifest).digest('hex'),
  );
  for (const entry of entries) {
    const served = object(
      await (await get(origin, entry.path + 'release.json')).json(),
    );
    assert.equal(served.tag, entry.tag);
    assert.equal(served.commit, entry.commit);
  }
  const firstForward = entries.find((entry) => entry.tag === 'v3.1.0');
  assert.ok(firstForward, 'Missing the original v3.1.0 archive');
  assert.ok(firstForward.sourceSha256);
  const expectedReader = historicalReader({
    tag: firstForward.tag,
    commit: firstForward.commit,
    path: firstForward.path,
    sourceSha256: firstForward.sourceSha256,
  }).vaultCapabilities;
  assert.ok(expectedReader);
  assert.deepEqual(firstForward.vaultCapabilities, expectedReader);
  assert.deepEqual(baseline.vaultCapabilities, expectedReader);
  const originalWasm = await get(
    origin,
    firstForward.path + 'assets/nook_wasm_bg-BRqR_u5E.wasm',
  );
  assert.equal(
    createHash('sha256')
      .update(Buffer.from(await originalWasm.arrayBuffer()))
      .digest('hex'),
    'd346054d339d248e575032517e94144394875ad870e9dd9243c8162c427d9b0c',
  );
  const build: PreviewBuild = {
    channel: 'preview',
    commit: sha,
    preview,
    baseTag: releaseBaseTag(sha),
  };
  const metadata = await fetch(previewRequest(origin));
  assert.equal(
    metadata.status,
    200,
    '/release.json returned HTTP ' + metadata.status,
  );
  verifyPreviewMetadata({
    build,
    served: object(await metadata.json()),
    headers: metadata.headers,
  });
  const home = await (await get(origin, '/')).text();
  const formatBytes = Buffer.from(
    await (await get(origin, '/simple-vault-format.json')).arrayBuffer(),
  );
  const formatDigest = createHash('sha256').update(formatBytes).digest('hex');
  assert.ok(
    home.includes(`<meta name="nook-vault-format" content="${formatDigest}">`),
    'Wrong running application format report',
  );
  const format = object(JSON.parse(formatBytes.toString('utf8')));
  formatLineage(format.vaultFormatLineage);
  verifyPreviewShell({ home, build });
  assert.match(home, /<script[^>]+src="\.\/assets\//);
  for (const page of ['/releases/', '/releases/ru']) {
    assert.equal(
      await (await get(origin, page)).text(),
      home.replaceAll('="./', '="../'),
      'Wrong Simple app shell at ' + page,
    );
  }

  for (const suffix of ['', 'identity/devices/add']) {
    const path = '/releases/v3.0.1/' + suffix;
    const response = await get(origin, path, 302);
    const location = response.headers.get('location');
    assert.ok(location, `Missing redirect on ${path}`);
    assert.equal(
      new URL(location, origin).href,
      new URL('/simple/' + suffix, origin).href,
    );
  }

  for (const [path, file] of [
    ['', 'index.html'],
    ['identity/devices/add', 'identity/devices/add.html'],
    ['release.json', 'release.json'],
    ['assets/index-BSG8qDSx.js', 'assets/index-BSG8qDSx.js'],
    ['assets/nook_wasm_bg-Caem8Ktx.wasm', 'assets/nook_wasm_bg-Caem8Ktx.wasm'],
  ] as const) {
    const response = await get(origin, '/simple/' + path);
    const bytes = Buffer.from(await response.arrayBuffer());
    assert.equal(
      createHash('sha256').update(bytes).digest('hex'),
      hashes.get(file),
      `Wrong archive bytes at /simple/${path}`,
    );
    if (file === 'release.json')
      assert.equal(
        object(JSON.parse(bytes.toString())).commit,
        baseline.commit,
      );
  }
}

if (import.meta.main) {
  const origin = process.argv[2];
  assert.ok(origin, 'Expected the Simple preview origin');
  const sha = process.env.HEAD_SHA;
  const preview = process.env.DEPLOYMENT_TAG;
  assert.ok(sha && preview, 'Expected exact preview commit and deployment tag');
  await verifySimplePreview(origin, sha, preview);
}
