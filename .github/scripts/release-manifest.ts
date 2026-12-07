import { constants } from 'node:buffer';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { ReleaseTag } from './simple-release-archive.ts';
import { object, readObject } from './simple-release-catalog.ts';
import { currentFormat } from './simple-vault-format.ts';
import { inventoryFile } from './release-inventory.ts';

export function publishManifest(tagName: string, sha: string): void {
  const tag = new ReleaseTag(tagName);
  const head = execFileSync('git', ['rev-parse', 'HEAD'], {
    encoding: 'utf8',
  }).trim();
  if (sha !== head || tag.commit() !== head)
    throw new Error('Release manifest tag, commit and checkout differ');
  const inventory = object(
    JSON.parse(
      execFileSync('git', ['show', head + ':' + inventoryFile], {
        encoding: 'utf8',
        maxBuffer: constants.MAX_LENGTH,
      }),
    ),
  );
  const directory = 'nook-app/nook-web/nook-vault-simple/dist';
  const metadata = readObject(join(directory, 'release.json'));
  if (metadata.tag !== tagName || metadata.commit !== head)
    throw new Error('Simple build does not match the release manifest');
  const simple = currentFormat(
    directory,
    readFileSync(join(directory, 'index.html'), 'utf8'),
  );
  const published = {
    ...inventory,
    product: { ...object(inventory.product), tag: tagName, commit: head },
    simple,
  };
  // This packaged resource is also the upload source for the GitHub Release attachment.
  writeFileSync(
    join(directory, inventoryFile),
    JSON.stringify(published, (_key, value: unknown) => value, 2) + '\n',
  );
}

if (import.meta.main) {
  const { RELEASE_TAG, RELEASE_SHA } = process.env;
  if (!RELEASE_TAG || !RELEASE_SHA)
    throw new Error('Missing released tag or commit');
  publishManifest(RELEASE_TAG, RELEASE_SHA);
}
