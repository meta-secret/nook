import { execFileSync } from 'node:child_process';
import { stampPreview } from './simple-release-build.ts';
import { mkdirSync } from 'node:fs';
import { join } from 'node:path';
import {
  originalBaseline,
  readObject,
  writeBaselineRedirects,
  writeCatalog,
} from './simple-release-catalog.ts';

const dist = 'nook-app/nook-web/nook-vault-simple/dist';
stampPreview(dist, process.env.HEAD_SHA, process.env.DEPLOYMENT_TAG);
execFileSync(
  'task',
  ['--taskfile', 'infra/release-history/Taskfile.yml', 'stage'],
  {
    stdio: 'inherit',
  },
);
const metadata = readObject(join(dist, 'simple/release.json'));
const directory = join(dist, 'releases');
mkdirSync(directory, { recursive: true });
writeCatalog(directory, { releases: [originalBaseline(metadata)] });
writeBaselineRedirects(dist);
