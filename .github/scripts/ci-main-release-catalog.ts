import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import {
  catalogEntry,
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
writeCatalog(directory, { releases: [catalogEntry(source)] });
if (!process.argv[2]) writeBaselineRedirects(join(directory, '..'));
