import { finishPreview } from './simple-preview.ts';
import { execFileSync } from 'node:child_process';
import { releaseBaseTag, stampPreview } from './simple-release-build.ts';
import { stagePublishedReaders } from './simple-release-nonproduction.ts';
import { join } from 'node:path';
import {
  originalBaseline,
  readObject,
  writeBaselineRedirects,
} from './simple-release-catalog.ts';

const dist = 'nook-app/nook-web/nook-vault-simple/dist';
const sha = process.env.HEAD_SHA;
if (!sha) throw new Error('Expected the exact Simple preview commit');
const build = stampPreview(
  dist,
  sha,
  process.env.DEPLOYMENT_TAG,
  releaseBaseTag(sha),
);
execFileSync(
  'task',
  ['--taskfile', 'infra/release-history/Taskfile.yml', 'stage'],
  {
    stdio: 'inherit',
  },
);
const metadata = readObject(join(dist, 'simple/release.json'));
await stagePublishedReaders(dist, originalBaseline(metadata));
writeBaselineRedirects(dist);
finishPreview({ dist, build });
