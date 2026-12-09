import releaseRoutes from '../../nook-app/nook-web/nook-web-shared/config/generated-release-routes.json' with { type: 'json' };
import { archivedFormat, currentFormat } from './simple-vault-format.ts';
import { requireSimpleRelease } from './simple-release-version.ts';
import {
  type CatalogEntry,
  historicalReader,
  publicationEntry,
  record,
  originalBaseline,
  readObject,
  writeCatalog,
  writeBaselineRedirects,
} from './simple-release-catalog.ts';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { isDeepStrictEqual } from 'node:util';
import {
  appendFileSync,
  existsSync,
  globSync,
  copyFileSync,
  mkdirSync,
  mkdtempSync,
  renameSync,
  rmSync,
  readFileSync,
  readdirSync,
  writeFileSync,
} from 'node:fs';
import { join, resolve } from 'node:path';

export class ReleaseTag {
  readonly value: string;
  constructor(value: string) {
    requireSimpleRelease(value);
    this.value = value;
  }

  get path(): string {
    return `/releases/${this.value}/`;
  }

  get vanityHost(): string {
    const label = `simple-${this.value.replaceAll('.', '-')}`;
    if (/^simple-v[0-9]+-[0-9]+-[0-9]+$/.test(label) && label.length <= 63)
      return `${label}.nokey.sh`;
    // Preserve case-sensitive prerelease and build labels without DNS alias collisions.
    return `simple-release-${createHash('sha256').update(this.value).digest('hex').slice(0, 48)}.nokey.sh`;
  }

  commit(): string {
    return execFileSync(
      'git',
      ['rev-parse', '--verify', `refs/tags/${this.value}^{commit}`],
      { encoding: 'utf8' },
    ).trim();
  }
}

function checkedMetadata(
  directory: string,
  tag: ReleaseTag,
  requireFormat = false,
  commit = tag.commit(),
): CatalogEntry {
  const metadata = readObject(join(directory, 'release.json'));
  const shell = readFileSync(join(directory, 'index.html'), 'utf8');
  if (
    metadata.tag !== tag.value ||
    metadata.commit !== commit ||
    !shell.includes('name="nook-app-kind" content="simple"')
  )
    throw new Error(
      `Simple archive identity does not match ${tag.value} at ${commit}`,
    );
  const format = requireFormat
    ? currentFormat(directory, shell)
    : archivedFormat(directory, shell);
  return {
    tag: tag.value,
    commit,
    path: tag.path,
    ...(format ? { vaultFormatLineage: format.vaultFormatLineage } : {}),
    ...(format && format.vaultCapabilities
      ? { vaultCapabilities: format.vaultCapabilities }
      : {}),
  };
}

/** The format report is bound to the HTML and WASM; the packaged release manifest
 * independently binds that measured reader to the exact tag and commit. */
function hasPackagedReader(directory: string, row: CatalogEntry): boolean {
  const file = join(directory, 'release-manifest.json');
  if (!row.vaultCapabilities || !existsSync(file)) return false;
  const manifest = readObject(file);
  const { product, simple } = manifest;
  if (!record(product) || !record(simple)) return false;
  return (
    product.tag === row.tag &&
    product.commit === row.commit &&
    isDeepStrictEqual(row.vaultCapabilities, simple.vaultCapabilities) &&
    isDeepStrictEqual(row.vaultFormatLineage, simple.vaultFormatLineage)
  );
}

const escapedFile = /[^A-Za-z0-9_.,@+=/ -]/;
const chooserFiles = new Set([
  './releases/',
  ...releaseRoutes.map((route) => './releases/' + route.file),
]);
const archiveSiteControls = new Set([
  '_worker.js',
  '_routes.json',
  '_redirects',
  'simple',
]);

function checkMember(file: string): void {
  if (
    !file.startsWith('./') ||
    (file.startsWith('./releases/') &&
      !chooserFiles.has(file)) ||
    file === './releases' ||
    escapedFile.test(file) ||
    file
      .split('/')
      .slice(1)
      .some(
        (segment, depth) =>
          segment === '.' ||
          segment === '..' ||
          (depth === 0 && archiveSiteControls.has(segment)),
      )
  )
    throw new Error(`Unsupported Simple archive member: ${file}`);
}

/** Mount the deployment's chooser beside an otherwise pinned application. */
function mountChooser(directory: string, tag: ReleaseTag): void {
  const aliases = join(directory, 'releases');
  if (!existsSync(join(aliases, 'index.html'))) return;
  const adapter = 'archived-chooser-navigation.js';
  copyFileSync(
    new URL('./' + adapter, import.meta.url),
    join(directory, adapter),
  );
  const chooserPaths = releaseRoutes.map((route) => '/releases/' + route.suffix).join(',');
  const marker = '<meta name="nook-app-kind" content="simple"';
  for (const file of globSync('**/*.html', {
    cwd: directory,
    exclude: ['assets', 'releases'],
  })) {
    const path = join(directory, file);
    const html = readFileSync(path, 'utf8');
    if (html.includes(marker)) {
      writeFileSync(
        path,
        html.replace(
          marker,
          `<script type="module" data-nook-archive-tag="${tag.value}" data-nook-chooser-paths="${chooserPaths}" src="${tag.path}${adapter}"></script>\n    ${marker}`,
        ),
      );
    }
  }
  // Bookmarks, copied links and middle clicks can reach either archived alias
  // without executing its workspace. These documents do not boot archived JS.
  for (const { file, suffix } of releaseRoutes) {
    const destination = '/releases/' + suffix;
    writeFileSync(
      join(aliases, file),
      `<!doctype html><meta charset="utf-8"><meta http-equiv="refresh" content="0;url=${destination}">\n`,
    );
  }
}

export class SimpleReleaseArchive {
  readonly dist: string;
  readonly cache: string;
  constructor(dist: string, cache: string) {
    this.dist = dist;
    this.cache = cache;
  }

  pack(tag: ReleaseTag): void {
    if (!hasPackagedReader(this.dist, checkedMetadata(this.dist, tag, true)))
      throw new Error('Packaged release manifest and measured reader disagree');
    mkdirSync(this.cache, { recursive: true });
    const file = join(this.cache, `${tag.value}.tar.gz`);
    const staging = mkdtempSync(join(this.cache, '.packing-'));
    const tar = join(staging, 'simple.tar');
    try {
      // GNU tar normalizes the file metadata. gzip omits its timestamp and filename.
      execFileSync('tar', [
        '--sort=name',
        '--mtime=@0',
        '--owner=0',
        '--group=0',
        '--numeric-owner',
        '--mode=u+rwX,go+rX,go-w',
        '--format=gnu',
        '-cf',
        tar,
        '-C',
        this.dist,
        '.',
      ]);
      execFileSync('gzip', ['-n', '--', tar]);
      renameSync(tar + '.gz', file);
    } finally {
      rmSync(staging, { recursive: true, force: true });
    }
  }

  unpack(tag: ReleaseTag, commit = tag.commit()): CatalogEntry {
    const file = join(this.cache, `${tag.value}.tar.gz`);
    const names = execFileSync('tar', ['-tzf', file], { encoding: 'utf8' })
      .trimEnd()
      .split('\n');
    names.forEach(checkMember);
    // A regular member can otherwise be extracted through an earlier symlink.
    const types = execFileSync('tar', ['-tvzf', file], { encoding: 'utf8' })
      .trimEnd()
      .split('\n');
    if (types.some((member) => !/^[-d]/.test(member)))
      throw new Error(`Unsupported file type in Simple archive ${tag.value}`);
    const destination = join(this.dist, 'releases', tag.value);
    mkdirSync(destination);
    execFileSync('tar', [
      '--no-same-owner',
      '--no-same-permissions',
      '-xzf',
      file,
      '-C',
      destination,
    ]);
    const measured = checkedMetadata(destination, tag, false, commit);
    const sourceSha256 = createHash('sha256')
      .update(readFileSync(file))
      .digest('hex');
    const evidence = { tag: tag.value, commit, path: tag.path, sourceSha256 };
    const entry = historicalReader({
      ...measured,
      sourceSha256,
      ...(hasPackagedReader(destination, measured)
        ? { vaultCapabilityEvidence: evidence }
        : {}),
    });
    mountChooser(destination, tag);
    return entry;
  }
}

export function stage(archive: SimpleReleaseArchive, active: ReleaseTag): void {
  const catalogDir = join(archive.dist, 'releases');
  mkdirSync(catalogDir, { recursive: true });
  // GitHub published_at is observed outside immutable archives. A confirmed active draft
  // can follow already-published releases without guessing its future publication time.
  const publications = readObject(join(archive.cache, 'publications.json'));
  const entries: CatalogEntry[] = readdirSync(archive.cache)
    .filter((file) => file.endsWith('.tar.gz'))
    .map((file) => archive.unpack(new ReleaseTag(file.slice(0, -7))))
    .map((entry) => publicationEntry(entry, publications, active.value));
  if (!entries.some((entry) => entry.tag === active.value))
    throw new Error(
      'The active Simple release is missing from the archive set',
    );
  const baseline = checkedMetadata(
    join(archive.dist, 'simple'),
    new ReleaseTag('v3.0.1'),
  );
  if (entries.some((entry) => entry.tag === baseline.tag))
    throw new Error(
      'The first Simple release is reserved for its original mount',
    );
  entries.push(originalBaseline(baseline));
  entries.sort((a, b) => b.tag.localeCompare(a.tag, 'en', { numeric: true }));
  writeCatalog(catalogDir, { releases: entries });
  writeFileSync(
    join(catalogDir, '404.html'),
    'Unknown Nook release or resource\n',
  );
  // One redirect-only Pages project serves every version domain. No archived
  // application or provider credentials are ever served on these alias origins.
  const aliasDir = resolve('.nook/simple-release-links');
  mkdirSync(aliasDir, { recursive: true });
  writeFileSync(join(aliasDir, '404.html'), 'Unknown Nook release\n');
  const hosts = Object.fromEntries(
    entries.map((entry) => [new ReleaseTag(entry.tag).vanityHost, entry.path]),
  );
  writeFileSync(join(aliasDir, 'hosts.json'), JSON.stringify(hosts));
  copyFileSync(
    resolve('.github/scripts/simple-release-link-worker.js'),
    join(aliasDir, '_worker.js'),
  );
  // The pinned asset tree inherits the stable vault's HTTP security headers.
  appendFileSync(
    join(archive.dist, '_headers'),
    '\n/releases/*\n  Cache-Control: no-cache\n',
  );
  writeBaselineRedirects(archive.dist);
}

if (import.meta.main) {
  const archive = new SimpleReleaseArchive(
    resolve('nook-app/nook-web/nook-vault-simple/dist'),
    resolve('.nook/simple-archives'),
  );
  const requestedTag = process.env.RELEASE_TAG;
  if (!requestedTag) throw new Error('Invalid release tag');
  const tag = new ReleaseTag(requestedTag);
  const operation = process.argv[2];
  if (operation === 'pack') archive.pack(tag);
  else if (operation === 'stage') stage(archive, tag);
  else throw new Error('Expected pack or stage');
}
