import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export interface CatalogEntry {
  readonly tag: string;
  readonly commit: string;
  readonly path: string;
  readonly releasedAt?: string;
  readonly publicationPending?: true;
  readonly vaultCapabilities?: Record<string, unknown>;
  readonly vaultFormatLineage?: readonly string[];
  /** SHA-256 of the production archive, or the original baseline's complete file manifest. */
  readonly sourceSha256?: string;
}

export interface ReleaseCatalog {
  readonly releases: readonly CatalogEntry[];
}

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && Boolean(value) && !Array.isArray(value);
}

export function object(value: unknown): Record<string, unknown> {
  if (!record(value)) throw new Error('Expected a release catalog object');
  return value;
}

export function readObject(file: string): Record<string, unknown> {
  return object(JSON.parse(readFileSync(file, 'utf8')));
}

export function text(value: unknown): string {
  if (typeof value !== 'string')
    throw new Error('Expected release catalog text');
  return value;
}

export function list(value: unknown): readonly unknown[] {
  if (!Array.isArray(value))
    throw new Error('Expected release catalog entries');
  return value;
}

export function formatLineage(value: unknown): readonly string[] {
  const ids = list(value).map(text);
  if (
    !ids.length ||
    ids.some((id) => !/^[a-z][a-z0-9_]*$/.test(id)) ||
    new Set(ids).size !== ids.length
  )
    throw new Error('Invalid Simple vault format lineage');
  return ids;
}

export function releaseTime(value: unknown): string {
  const time = text(value);
  // GitHub REST returns UTC ISO 8601. The round trip rejects calendar overflow
  // (for example February 30), which Date.parse alone silently normalizes.
  if (
    !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z$/.test(time) ||
    !Number.isFinite(Date.parse(time)) ||
    new Date(time).toISOString() !== time.replace('Z', '.000Z')
  )
    throw new Error('Invalid Simple release publication time');
  return time;
}

export function publicationEntry(
  entry: CatalogEntry,
  publications: Record<string, unknown>,
  activeTag: string,
): CatalogEntry {
  if (!(entry.tag in publications)) return entry;
  const observation = publications[entry.tag];
  if (observation === 'draft') {
    if (entry.tag !== activeTag)
      throw new Error('Unexpected historical draft marker');
    return { ...entry, publicationPending: true };
  }
  return { ...entry, releasedAt: releaseTime(observation) };
}

export function catalogEntry(value: unknown): CatalogEntry {
  const entry = object(value);
  if (
    'publicationPending' in entry &&
    (entry.publicationPending !== true || 'releasedAt' in entry)
  )
    throw new Error('Conflicting Simple release publication evidence');
  return {
    tag: text(entry.tag),
    path: text(entry.path),
    commit: text(entry.commit),
    ...(entry.publicationPending === true
      ? { publicationPending: true as const }
      : {}),
    ...('releasedAt' in entry
      ? { releasedAt: releaseTime(entry.releasedAt) }
      : {}),
    ...('vaultFormatLineage' in entry
      ? { vaultFormatLineage: formatLineage(entry.vaultFormatLineage) }
      : {}),
    ...('vaultCapabilities' in entry
      ? { vaultCapabilities: object(entry.vaultCapabilities) }
      : {}),
    ...('sourceSha256' in entry
      ? { sourceSha256: text(entry.sourceSha256) }
      : {}),
  };
}

/** Both original production readers open nook_db at version 2 and require keyring
 * header version 1. The v3.0.1 development build has its own full file inventory.
 * Neither the tag nor the writer lineage alone identifies any reader behavior. */
export function historicalReader(entry: CatalogEntry): CatalogEntry {
  const digest = entry.sourceSha256;
  if (
    !digest ||
    !originalReaders.some(
      (reader) =>
        reader.tag === entry.tag &&
        reader.commit === entry.commit &&
        reader.path === entry.path &&
        reader.sources.includes(digest),
    )
  )
    return entry;
  return {
    ...entry,
    vaultCapabilities: {
      schemaVersion: 1,
      direct: 'baseline',
      migrationSources: [],
      readerProfile: 'simple-browser-keyring-v1',
    },
  };
}

const originalReaders = [
  {
    tag: 'v3.0.1',
    commit: '26cd6aac9ffdca3125ac17f1d8fd23314e7588d5',
    path: '/simple/',
    sources: [
      '6d9107e9be5fe8cc4b08e7b5f64d64ff93c7fde7e351ac9c976849ded5910157',
      '908a290f4c7c16c5c2128eab9ba702c2324097d6c578c3aa444dc8f71af5077d',
    ],
  },
  {
    tag: 'v3.1.0',
    commit: 'effde22148c1c329fbb377b0c5155fbf7c0b2a04',
    path: '/releases/v3.1.0/',
    sources: [
      'ee46365d012ad330715472eeb6da479ee3c84a5aa008960ab3dfa59ecee7a0c7',
    ],
  },
];

/** The file inventory covers every original asset, including the separate extension ZIP. */
export function originalBaseline(
  source: unknown,
  inventory = 'infra/release-history/v3.0.1/site.sha256',
): CatalogEntry {
  const pinned = readObject('infra/release-history/v3.0.1/format.json');
  const original = object(source);
  if (pinned.tag !== original.tag || pinned.commit !== original.commit)
    throw new Error('Unexpected original Simple release identity');
  return historicalReader(
    catalogEntry({
      ...original,
      releasedAt: releaseTime(pinned.releasedAt),
      vaultFormatLineage: formatLineage(pinned.vaultFormatLineage),
      path: '/simple/',
      sourceSha256: createHash('sha256')
        .update(readFileSync(inventory))
        .digest('hex'),
    }),
  );
}

export function writeCatalog(directory: string, catalog: ReleaseCatalog): void {
  writeFileSync(join(directory, 'index.json'), JSON.stringify(catalog) + '\n');
}

/** The original v3.0.1 router understands only its /simple/ mount. */
export function writeBaselineRedirects(dist: string): void {
  const file = join(dist, '_redirects');
  const prior = existsSync(file) ? readFileSync(file, 'utf8') : '';
  const rules =
    '/releases/v3.0.1 /simple/ 302\n/releases/v3.0.1/* /simple/:splat 302\n';
  if (!prior.includes(rules)) writeFileSync(file, rules + prior);
}
