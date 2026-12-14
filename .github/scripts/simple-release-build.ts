import { execFileSync } from 'node:child_process';
import { requireSimpleRelease } from './simple-release-version.ts';
import { currentFormat } from './simple-vault-format.ts';
import { globSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { readObject, text } from './simple-release-catalog.ts';

const stamp =
  /(<script type="application\/json" id="nook-release-build">)[^<]*(<\/script>)/;
const dist = 'nook-app/nook-web/nook-vault-simple/dist';

function commit(value: unknown): string {
  const sha = text(value);
  if (!/^[a-f0-9]{40}$/.test(sha))
    throw new Error('Expected exact Simple build commit');
  return sha;
}

export function releaseBaseTag(sha: string): string {
  const tag = execFileSync(
    'git',
    [
      'describe',
      '--first-parent',
      '--tags',
      '--abbrev=0',
      '--match',
      'v[0-9]*.[0-9]*.[0-9]*',
      commit(sha),
    ],
    { encoding: 'utf8' },
  ).trim();
  requireSimpleRelease(tag);
  return tag;
}

function embed(directory: string, identity: Record<string, string>): void {
  const build = JSON.stringify(identity).replaceAll('<', '\\u003c');
  const root = readFileSync(join(directory, 'index.html'), 'utf8');
  currentFormat(directory, root);
  if (!stamp.test(root))
    throw new Error('Missing Simple build identity placeholder');

  for (const file of globSync('**/*.html', {
    cwd: directory,
    exclude: ['simple', 'releases/v*'],
  })) {
    const path = join(directory, file);
    const shell = readFileSync(path, 'utf8');
    if (stamp.test(shell))
      writeFileSync(
        path,
        shell.replace(
          stamp,
          (_match, open: string, close: string) => open + build + close,
        ),
      );
  }
}

export type PreviewBuild = {
  readonly channel: 'preview';
  readonly commit: string;
  readonly preview: string;
  readonly baseTag: string;
};

export function stampPreview(
  directory: string,
  sha: unknown,
  deployment: unknown,
  baseTag: string,
): PreviewBuild {
  const preview = text(deployment);
  if (!/^[a-z0-9]([a-z0-9-]{0,58}[a-z0-9])?$/.test(preview))
    throw new Error('Invalid Simple preview name');
  requireSimpleRelease(baseTag);
  const build: PreviewBuild = {
    channel: 'preview',
    commit: commit(sha),
    preview,
    baseTag,
  };
  embed(directory, build);
  writeFileSync(join(directory, 'release.json'), JSON.stringify(build) + '\n');
  return build;
}

if (import.meta.main) {
  if (process.argv[2] === 'development') {
    const sha = commit(process.env.GITHUB_SHA);
    const build = {
      channel: 'development',
      commit: sha,
      baseTag: releaseBaseTag(sha),
    };
    embed(dist, build);
    writeFileSync(join(dist, 'release.json'), JSON.stringify(build) + '\n');
  } else if (process.argv[2] === 'release') {
    const data = readObject(join(dist, 'release.json'));
    const version = text(data.version);
    if (data.tag !== 'v' + version)
      throw new Error('Simple release tag and version disagree');
    embed(dist, { version, tag: data.tag, commit: commit(data.commit) });
  } else throw new Error('Expected development or release');
}
