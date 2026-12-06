import { createHash } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

export interface CatalogEntry {
  readonly tag: string;
  readonly commit: string;
  readonly path: string;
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

export function catalogEntry(value: unknown): CatalogEntry {
  const entry = object(value);
  return {
    tag: text(entry.tag),
    path: text(entry.path),
    commit: text(entry.commit),
    ...('sourceSha256' in entry
      ? { sourceSha256: text(entry.sourceSha256) }
      : {}),
  };
}

/** The file inventory covers every original asset, including the separate extension ZIP. */
export function originalBaseline(source: unknown): CatalogEntry {
  return catalogEntry({
    ...object(source),
    path: '/simple/',
    sourceSha256: createHash('sha256')
      .update(readFileSync('infra/release-history/v3.0.1/site.sha256'))
      .digest('hex'),
  });
}

function html(text: string): string {
  return text
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');
}

function links(entries: readonly CatalogEntry[]): string {
  return entries
    .map(
      (entry) =>
        `<li><a href="${html(entry.path)}">${html(entry.tag)}</a></li>`,
    )
    .join('');
}

export function writeCatalog(directory: string, catalog: ReleaseCatalog): void {
  writeFileSync(join(directory, 'index.json'), JSON.stringify(catalog) + '\n');
  for (const language of ['en', 'ru'] as const) {
    const translations = readObject(
      `nook-app/nook-platform/nook-app-common/locales/${language}.json`,
    );
    const labels = object(translations.release_catalog);
    const document = `<!doctype html>
<html lang="${language}"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>${html(text(labels.title))}</title>
<nav><a hreflang="en" lang="en" href="/releases/">English</a> · <a hreflang="ru" lang="ru" href="/releases/ru">Русский</a></nav>
<main><h1>${html(text(labels.title))}</h1><ul>${links(catalog.releases)}</ul>
</main></html>\n`;
    writeFileSync(
      join(directory, language === 'en' ? 'index.html' : 'ru.html'),
      document,
    );
  }
}

/** The original v3.0.1 router understands only its /simple/ mount. */
export function writeBaselineRedirects(dist: string): void {
  const file = join(dist, '_redirects');
  const prior = existsSync(file) ? readFileSync(file, 'utf8') : '';
  const rules =
    '/releases/v3.0.1 /simple/ 302\n/releases/v3.0.1/* /simple/:splat 302\n';
  if (!prior.includes(rules)) writeFileSync(file, rules + prior);
}
