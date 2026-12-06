import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { test } from 'node:test';
import {
  firstRegistryBase,
  precedingStable,
  publishedRegistry,
  registryFile,
  reviewedPredecessor,
  stageGitBase,
  stageRegistryBase,
} from './format-registry-base.ts';

void test('a pull request compares with its base Git object even after editing its working copy', (t) => {
  const original = process.cwd();
  const directory = mkdtempSync(join(tmpdir(), 'nook-format-base-'));
  t.after(() => {
    process.chdir(original);
    rmSync(directory, { recursive: true, force: true });
  });
  process.chdir(directory);
  mkdirSync(dirname(registryFile), { recursive: true });
  const data = { schemaVersion: 1, objects: [{ id: 'original' }] };
  writeFileSync(registryFile, JSON.stringify(data));
  execFileSync('git', ['init', '-q']);
  execFileSync('git', ['add', registryFile]);
  execFileSync('git', [
    '-c',
    'user.name=Fixture',
    '-c',
    'user.email=fixture@example.invalid',
    'commit',
    '-qm',
    'Prior',
  ]);
  const sha = execFileSync('git', ['rev-parse', 'HEAD'], {
    encoding: 'utf8',
  }).trim();
  writeFileSync(registryFile, '{}');
  stageGitBase(sha, 'input');
  assert.deepEqual(
    JSON.parse(readFileSync('input/previous.json', 'utf8')),
    data,
  );
  assert.throws(() => stageRegistryBase('input', sha), /missing/);
  assert.throws(() => stageGitBase('missing'), /exact Git base/);
  stageRegistryBase('input', firstRegistryBase);
  assert.equal(existsSync('input/previous.json'), false);
  assert.equal(readFileSync('input/baseline', 'utf8'), firstRegistryBase);
  stageGitBase(sha, 'input');
  assert.equal(existsSync('input/baseline'), false);
});

void test('released predecessors follow public chronology across backports, draft releases and retries', () => {
  const release = (name: string, day: string) => ({
    tag_name: name,
    published_at: '2026-12-' + day + 'T12:00:00Z',
    draft: false,
    prerelease: false,
  });
  const original = release('v3.1.0', '01');
  const major = release('v4.0.0', '02');
  const backport = release('v3.1.1', '03');
  const active = release('v4.1.0', '05');
  const releases = [
    { ...release('v5.0.0-rc.1', '06'), prerelease: true },
    { ...release('v5.0.0', '07'), draft: true },
    backport,
    original,
    major,
    active,
  ];
  assert.equal(precedingStable(releases, 'v5.0.0').tag_name, active.tag_name);
  assert.equal(
    precedingStable(releases, active.tag_name).tag_name,
    backport.tag_name,
  );
  assert.equal(
    precedingStable(releases, backport.tag_name).tag_name,
    major.tag_name,
  );
  assert.throws(
    () =>
      precedingStable([...releases, release('v3.1.2', '05')], active.tag_name),
    /ambiguous/,
  );
  assert.throws(
    () => precedingStable([...releases, release('v3.1.2', '05')], 'v6.0.0'),
    /unique/,
  );
  assert.throws(() => precedingStable([], active.tag_name), /unique/);
});

void test('only the exact prior release attachment supplies a baseline', () => {
  const tag = 'v3.2.0';
  const sha = 'a'.repeat(40);
  const registry = { schemaVersion: 1, objects: [{ id: 'a' }] };
  const manifest = { product: { tag, commit: sha }, formatRegistry: registry };
  const bytes = Buffer.from(JSON.stringify(manifest));
  const digest = 'sha256:' + createHash('sha256').update(bytes).digest('hex');
  assert.deepEqual(publishedRegistry(bytes, digest, tag, sha), registry);
  assert.throws(() => publishedRegistry(bytes, 'other', tag, sha), /digest/);
  assert.throws(
    () => publishedRegistry(bytes, digest, 'v5.0.0', sha),
    /identity/,
  );
  assert.throws(
    () => publishedRegistry(bytes, digest, tag, 'c'.repeat(40)),
    /identity/,
  );
});

void test('first publication after two reviewed source revisions selects the immutable preceding commit', (t) => {
  const original = process.cwd();
  const directory = mkdtempSync(join(tmpdir(), 'nook-first-registry-'));
  t.after(() => {
    process.chdir(original);
    rmSync(directory, { recursive: true, force: true });
  });
  process.chdir(directory);
  function git(...args: string[]) {
    return execFileSync(
      'git',
      [
        '-c',
        'user.name=Fixture',
        '-c',
        'user.email=fixture@example.invalid',
        ...args,
      ],
      { encoding: 'utf8' },
    ).trim();
  }
  git('init', '-q');
  git('commit', '--allow-empty', '-qm', 'Last legacy release');
  const anchor = git('rev-parse', 'HEAD');
  git('update-ref', 'refs/remotes/origin/main', anchor);
  mkdirSync(dirname(registryFile), { recursive: true });
  for (const value of ['initial', 'reviewed', 'candidate']) {
    writeFileSync(registryFile, JSON.stringify({ value }));
    git('add', registryFile);
    git('commit', '-qm', value);
    if (value === 'initial') assert.equal(reviewedPredecessor(anchor), anchor);
    git('update-ref', 'refs/remotes/origin/main', 'HEAD');
  }
  const previous = reviewedPredecessor(anchor);
  assert.equal(previous, git('rev-parse', 'HEAD^1'));
  stageGitBase(previous, 'input');
  assert.deepEqual(JSON.parse(readFileSync('input/previous.json', 'utf8')), {
    value: 'reviewed',
  });
  git('rm', '-q', registryFile);
  git('commit', '-qm', 'Remove registry');
  git('update-ref', 'refs/remotes/origin/main', 'HEAD');
  git('commit', '--allow-empty', '-qm', 'Candidate after missing history');
  assert.throws(() => reviewedPredecessor(anchor), /missing/);
});
