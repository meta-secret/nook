import { createHash } from 'node:crypto';
import {
  mkdirSync,
  mkdtempSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs';
import { join } from 'node:path';
import { ReleaseTag, SimpleReleaseArchive } from './simple-release-archive.ts';
import {
  catalogEntry,
  list,
  object,
  writeCatalog,
  type CatalogEntry,
} from './simple-release-catalog.ts';

const index = 'https://simple.nokey.sh/releases/index.json';
const downloads = 'https://github.com/meta-secret/nook/releases/download/';

async function get(url: string): Promise<Response> {
  const response = await fetch(url, { signal: AbortSignal.timeout(120000) });
  if (!response.ok)
    throw new Error('Missing published Simple archive resource: ' + url);
  return response;
}

/** Reuse the live production archive inventory, never its unverified executable links.
 * Every forward archive is independently fetched from its fixed GitHub Release URL. */
export async function stagePublishedReaders(
  dist: string,
  baseline: CatalogEntry,
  request = get,
): Promise<void> {
  const published = list(
    object(await (await request(index)).json()).releases,
  ).map(catalogEntry);
  const tags = new Set(published.map((entry) => entry.tag));
  if (
    tags.size !== published.length ||
    !tags.has(baseline.tag) ||
    !tags.has('v3.1.0')
  )
    throw new Error('Missing or duplicate published reader');
  const releases = join(dist, 'releases');
  mkdirSync(releases, { recursive: true });
  const temporary = mkdtempSync(join(dist, '.staging-readers-'));
  try {
    mkdirSync(join(temporary, 'releases'));
    const archive = new SimpleReleaseArchive(temporary, temporary);
    const rows: CatalogEntry[] = [baseline];
    for (const row of published) {
      if (row.tag === baseline.tag) continue;
      const tag = new ReleaseTag(row.tag);
      if (
        row.path !== tag.path ||
        !/^[0-9a-f]{40}$/.test(row.commit) ||
        !row.sourceSha256
      )
        throw new Error('Invalid published Simple reader identity');
      const url =
        downloads + encodeURIComponent(tag.value) + '/nook-simple-site.tar.gz';
      const payload = Buffer.from(await (await request(url)).arrayBuffer());
      if (
        createHash('sha256').update(payload).digest('hex') !== row.sourceSha256
      )
        throw new Error(
          'Published Simple archive digest mismatch for ' + tag.value,
        );
      const file = join(temporary, tag.value + '.tar.gz');
      writeFileSync(file, payload);
      const unpacked = archive.unpack(tag, row.commit);
      rmSync(file);
      rows.push({
        ...unpacked,
        ...(row.releasedAt ? { releasedAt: row.releasedAt } : {}),
        ...(row.publicationPending ? { publicationPending: true } : {}),
      });
    }
    for (const row of rows.slice(1)) {
      const destination = join(releases, row.tag);
      rmSync(destination, { recursive: true, force: true });
      renameSync(join(temporary, 'releases', row.tag), destination);
    }
    writeCatalog(releases, { releases: rows });
  } finally {
    rmSync(temporary, { recursive: true, force: true });
  }
}
