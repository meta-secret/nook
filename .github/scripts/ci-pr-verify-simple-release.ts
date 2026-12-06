import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { catalogEntry, list, object } from './simple-release-catalog.ts';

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

export async function verifySimplePreview(origin: string): Promise<void> {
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
  const baseline = list(catalog.releases)
    .map(catalogEntry)
    .find((entry) => entry.tag === 'v3.0.1');
  assert.ok(baseline, 'Missing v3.0.1 in preview catalog');
  assert.equal(baseline.path, '/simple/');
  assert.equal(
    baseline.sourceSha256,
    createHash('sha256').update(manifest).digest('hex'),
  );
  for (const page of ['/releases/', '/releases/ru']) {
    assert.match(
      await (await get(origin, page)).text(),
      /href="\/simple\/">v3\.0\.1<\/a>/,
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
  await verifySimplePreview(origin);
}
