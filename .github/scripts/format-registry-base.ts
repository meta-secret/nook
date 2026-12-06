import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { constants } from 'node:buffer';
import {
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { list, object, releaseTime, text } from './simple-release-catalog.ts';
import { requireSimpleRelease } from './simple-release-version.ts';

export const registryFile = 'tools/format-registry/history.json';
export const firstRegistryBase = 'effde22148c1c329fbb377b0c5155fbf7c0b2a04';
const legacyRelease = 'v3.1.0';
const input = '.nook/format-registry-input';

function git(args: string[]) {
  return execFileSync('git', args, {
    encoding: 'utf8',
    maxBuffer: constants.MAX_LENGTH,
  });
}

export function stageRegistryBase(
  directory: string,
  sha: string,
  previous?: Record<string, unknown>,
  releasedPrefix = false,
) {
  if (!/^[a-f0-9]{40}$/.test(sha))
    throw new Error('Expected a full preceding commit ID');
  if (!previous && sha !== firstRegistryBase)
    throw new Error('Previous canonical format registry is missing at ' + sha);
  mkdirSync(directory, { recursive: true });
  const name = previous
    ? releasedPrefix
      ? 'released.json'
      : 'previous.json'
    : 'baseline';
  for (const other of ['released.json', 'previous.json', 'baseline']) {
    if (other !== name) rmSync(join(directory, other), { force: true });
  }
  writeFileSync(
    join(directory, name),
    previous ? JSON.stringify(previous) : sha,
  );
}

function containsRegistry(sha: string) {
  return (
    git(['ls-tree', '--name-only', sha, '--', registryFile]).trim() ===
    registryFile
  );
}

export function reviewedPredecessor(anchor: string) {
  const base = git(['merge-base', 'HEAD^1', 'refs/remotes/origin/main']).trim();
  if (git(['merge-base', anchor, base]).trim() !== anchor)
    throw new Error(
      'Release source does not descend from the registry bootstrap',
    );
  if (containsRegistry(base)) return base;
  if (
    git([
      'log',
      '-1',
      '--format=%H',
      anchor + '..' + base,
      '--',
      registryFile,
    ]).trim()
  )
    throw new Error('Previously recorded source registry is missing');
  return anchor;
}

export function stageGitBase(sha: string, directory = input) {
  if (!/^[a-f0-9]{40}$/.test(sha))
    throw new Error('Expected the exact Git base SHA');
  if (!containsRegistry(sha)) return stageRegistryBase(directory, sha);
  stageRegistryBase(
    directory,
    sha,
    object(JSON.parse(git(['show', sha + ':' + registryFile]))),
  );
}

/** A rerun of a published tag compares against the stable release that preceded it. */
export function precedingStable(
  releases: readonly Record<string, unknown>[],
  requested: string,
) {
  const current = releases.find(
    (item) => item.tag_name === requested && item.draft === false,
  );
  const publishedAt = current ? releaseTime(current.published_at) : '';
  const stable = releases
    .filter(
      (item) =>
        item.tag_name !== requested &&
        item.draft === false &&
        item.prerelease === false,
    )
    .map((item) => ({ item, time: releaseTime(item.published_at) }));
  if (publishedAt && stable.some(({ time }) => time === publishedAt))
    throw new Error('Stable release publication order is ambiguous');
  const candidates = stable
    .filter(({ time }) => !publishedAt || time < publishedAt)
    .sort((a, b) => b.time.localeCompare(a.time));
  const latest = candidates[0];
  if (!latest || latest.time === candidates[1]?.time)
    throw new Error('No unique preceding stable release');
  return latest.item;
}

export function publishedRegistry(
  bytes: Buffer,
  digest: unknown,
  tag: string,
  sha: string,
) {
  if ('sha256:' + createHash('sha256').update(bytes).digest('hex') !== digest)
    throw new Error('Previous release manifest digest differs for ' + tag);
  const manifest = object(JSON.parse(bytes.toString('utf8')));
  const identity = object(manifest.product);
  if (identity.tag !== tag || identity.commit !== sha)
    throw new Error('Previous release manifest identity differs for ' + tag);
  return object(manifest.formatRegistry);
}

async function stagePublishedBase(requested: string) {
  requireSimpleRelease(requested);
  const { GITHUB_API_URL, GITHUB_REPOSITORY, GITHUB_TOKEN } = process.env;
  if (!GITHUB_API_URL || !GITHUB_REPOSITORY || !GITHUB_TOKEN)
    throw new Error('Expected authenticated GitHub Release inputs');
  async function get(path: string, accept: string) {
    const response = await fetch(
      GITHUB_API_URL + '/repos/' + GITHUB_REPOSITORY + path,
      { headers: { accept, authorization: 'Bearer ' + GITHUB_TOKEN } },
    );
    if (!response.ok)
      throw new Error(
        'GitHub release lookup failed: ' + path + ' (' + response.status + ')',
      );
    return response;
  }
  const releases: Record<string, unknown>[] = [];
  for (let page = 1; ; page++) {
    const batch = list(
      await (
        await get(
          '/releases?per_page=100&page=' + page,
          'application/vnd.github+json',
        )
      ).json(),
    ).map(object);
    releases.push(...batch);
    if (batch.length < 100) break;
  }
  const prior = precedingStable(releases, requested);
  const tag = text(prior.tag_name);
  requireSimpleRelease(tag);
  const sha = git([
    'rev-parse',
    '--verify',
    'refs/tags/' + tag + '^{commit}',
  ]).trim();
  const asset = list(prior.assets)
    .map(object)
    .find((entry) => entry.name === 'nook-release-manifest.json');
  if (!asset) {
    if (tag !== legacyRelease)
      throw new Error('Missing release manifest on ' + tag);
    if (sha !== firstRegistryBase)
      throw new Error('Legacy release commit differs from registry bootstrap');
    return stageGitBase(reviewedPredecessor(sha));
  }
  if (!Number.isSafeInteger(asset.id))
    throw new Error('Invalid release asset ID');
  const bytes = Buffer.from(
    await (
      await get(
        '/releases/assets/' + String(asset.id),
        'application/octet-stream',
      )
    ).arrayBuffer(),
  );
  stageRegistryBase(
    input,
    sha,
    publishedRegistry(bytes, asset.digest, tag, sha),
    git(['merge-base', 'HEAD', 'refs/remotes/origin/main']).trim() ===
      git(['rev-parse', 'HEAD']).trim(),
  );
}

export function runRegistry(mode: string, directory = input) {
  if (mode !== 'check' && mode !== 'update')
    throw new Error('Expected format registry check or update');
  const names = ['previous.json', 'released.json', 'baseline'].filter((name) =>
    existsSync(join(directory, name)),
  );
  const [name] = names;
  if (names.length !== 1 || !name)
    throw new Error('Expected exactly one preceding registry input');
  const file = join(directory, name);
  let previous = ['--previous', file];
  if (name === 'baseline') {
    if (readFileSync(file, 'utf8') !== firstRegistryBase)
      throw new Error('Unknown initial release boundary');
    previous = ['--bootstrap'];
  } else if (name === 'released.json') {
    if (mode !== 'check')
      throw new Error('The published release prefix is check-only');
    previous.push('--released-prefix');
  }
  execFileSync(
    'cargo',
    [
      ...(process.env.NOOK_FORMAT_REGISTRY_COVERAGE === '1'
        ? ['llvm-cov', 'run', '--no-report', '--no-clean']
        : ['run']),
      '--quiet',
      '--locked',
      '--manifest-path',
      'tools/format-registry/Cargo.toml',
      '--bin',
      'nook-format-registry',
      '--',
      mode,
      ...previous,
      '--snapshot',
      registryFile,
    ],
    { stdio: 'inherit' },
  );
}

if (import.meta.main) {
  const mode = process.argv[2];
  if (mode === 'release')
    await stagePublishedBase(text(process.env.RELEASE_TAG));
  else if (mode === 'base')
    stageGitBase(
      process.env.FORMAT_REGISTRY_BASE_SHA ||
        git(['merge-base', 'HEAD', 'refs/remotes/origin/main']).trim(),
    );
  else runRegistry(text(mode));
}
