import { mkdirSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { stagePublishedReaders } from './simple-release-nonproduction.ts';
import {
  originalBaseline,
  readObject,
  writeCatalog,
  writeBaselineRedirects,
} from './simple-release-catalog.ts';

const directory =
  process.argv[2] ||
  join('nook-app/nook-web/nook-vault-simple/dist', 'releases');
const source = readObject(
  'infra/release-history/development/v3.0.1/source.json',
);
mkdirSync(directory, { recursive: true });
if (process.argv[2]) {
  // The offline browser fixture serves the checked-in production baseline bytes.
  writeCatalog(directory, { releases: [originalBaseline(source)] });
} else {
  const dist = dirname(directory);
  await stagePublishedReaders(
    dist,
    originalBaseline(
      source,
      'infra/release-history/development/v3.0.1/site.sha256',
    ),
  );
  writeBaselineRedirects(dist);
}
