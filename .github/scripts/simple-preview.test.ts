import assert from 'node:assert/strict';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import type { PreviewBuild } from './simple-release-build.ts';
import {
  finishPreview,
  previewRequest,
  verifyPreviewMetadata,
} from './simple-preview.ts';

const build: PreviewBuild = {
  channel: 'preview',
  commit: 'a'.repeat(40),
  preview: '1892',
  baseTag: 'v3.6.0',
};

void test('final preview staging preserves policies and rejects stale files independently', () => {
  const dist = mkdtempSync(join(tmpdir(), 'preview-'));
  const headers = join(dist, '_headers');
  const shell = join(dist, 'index.html');
  const release = join(dist, 'release.json');
  const policies =
    '/*\n  X-Content-Type-Options: nosniff\n\n/assets/*\n  Cache-Control: immutable\n';
  const metadata = JSON.stringify(build);
  try {
    writeFileSync(headers, policies);
    writeFileSync(release, metadata);
    writeFileSync(
      shell,
      '<script type="application/json" id="nook-release-build">' +
        metadata +
        '</script>',
    );
    finishPreview({ dist, build });
    finishPreview({ dist, build });
    assert.equal(
      readFileSync(headers, 'utf8'),
      policies + '\n/release.json\n  Cache-Control: no-store\n',
    );
    writeFileSync(release, '{}');
    assert.throws(() => finishPreview({ dist, build }));
    writeFileSync(release, metadata);
    writeFileSync(shell, '<html></html>');
    assert.throws(() => finishPreview({ dist, build }), /shell identity/);
  } finally {
    rmSync(dist, { recursive: true });
  }
});

void test('release verification uses the public alias without redirects or query parameters', () => {
  const origin = 'https://pr-1892.nokey-simple.pages.dev';
  const request = previewRequest(origin);
  assert.equal(request.url, origin + '/release.json');
  assert.equal(request.redirect, 'manual');
  assert.equal(request.headers.get('cache-control'), 'no-cache, no-store');
});

void test('stale metadata fails with bounded diagnostics and no arbitrary headers or payload', () => {
  const headers = new Headers({
    'cf-cache-status': 'HIT',
    'cf-ray': 'a'.repeat(1000),
    'set-cookie': 'private',
    age: '52',
  });
  verifyPreviewMetadata({ build, headers, served: build });
  const served = {
    channel: build.channel,
    commit: 'b'.repeat(40),
    preview: build.preview,
    baseTag: build.baseTag,
    extra: 'private',
  };
  assert.throws(
    () => verifyPreviewMetadata({ build, headers, served }),
    (error: Error) => {
      assert.match(error.message, /cf-cache-status=HIT/);
      assert.match(error.message, /age=52/);
      assert.doesNotMatch(error.message, /cache-control=/);
      assert.ok(error.message.includes(served.commit));
      assert.doesNotMatch(error.message, /private|a{97}/);
      return true;
    },
  );
  const wrongPreview: PreviewBuild = {
    channel: build.channel,
    commit: build.commit,
    preview: '2',
    baseTag: build.baseTag,
  };
  assert.throws(() =>
    verifyPreviewMetadata({ build, headers, served: wrongPreview }),
  );
});
