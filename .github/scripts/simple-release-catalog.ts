import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export interface CatalogEntry {
  readonly tag: string;
  readonly commit: string;
  readonly path: string;
  readonly releasedAt?: string;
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
  if (
    !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/.test(
      time,
    ) ||
    !Number.isFinite(Date.parse(time))
  )
    throw new Error('Invalid Simple release timestamp');
  return time;
}

export function catalogEntry(value: unknown): CatalogEntry {
  const entry = object(value);
  return {
    tag: text(entry.tag),
    path: text(entry.path),
    commit: text(entry.commit),
    ...('releasedAt' in entry
      ? { releasedAt: releaseTime(entry.releasedAt) }
      : {}),
    ...('vaultFormatLineage' in entry
      ? { vaultFormatLineage: formatLineage(entry.vaultFormatLineage) }
      : {}),
    ...('sourceSha256' in entry
      ? { sourceSha256: text(entry.sourceSha256) }
      : {}),
  };
}

/** The file inventory covers every original asset, including the separate extension ZIP. */
export function originalBaseline(
  source: unknown,
  inventory = 'infra/release-history/v3.0.1/site.sha256',
): CatalogEntry {
  const pinned = readObject('infra/release-history/v3.0.1/format.json');
  const original = object(source);
  if (
    pinned.tag !== original.tag ||
    pinned.commit !== original.commit ||
    ('releasedAt' in original && original.releasedAt !== pinned.releasedAt) ||
    ('released_at' in original && original.released_at !== pinned.releasedAt)
  )
    throw new Error('Unexpected original Simple release identity');
  return catalogEntry({
    ...original,
    releasedAt: releaseTime(pinned.releasedAt),
    vaultFormatLineage: formatLineage(pinned.vaultFormatLineage),
    path: '/simple/',
    sourceSha256: createHash('sha256')
      .update(readFileSync(inventory))
      .digest('hex'),
  });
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
