import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { formatLineage, object, text } from './simple-release-catalog.ts';

/** Historical releases may predate the format report. Never run their JS during staging. */
export function archivedFormat(
  directory: string,
  shell: string,
  required: boolean,
): readonly string[] | false {
  const file = join(directory, 'simple-vault-format.json');
  const marker = shell.match(
    /<meta name="nook-vault-format" content="([0-9a-f]{64})">/,
  );
  if (
    !existsSync(file) &&
    !shell.includes('name="nook-vault-format"') &&
    !required
  )
    return false;
  const bytes = readFileSync(file);
  if (!marker || createHash('sha256').update(bytes).digest('hex') !== marker[1])
    throw new Error('Simple entry and compiled vault format report disagree');
  const report = object(JSON.parse(bytes.toString('utf8')));
  const asset = text(report.wasmAsset);
  if (
    !/^assets\/nook_wasm_bg-[\w-]+\.wasm$/.test(asset) ||
    createHash('sha256')
      .update(readFileSync(join(directory, asset)))
      .digest('hex') !== report.wasmSha256
  )
    throw new Error(
      'Simple vault format report does not match its compiled WASM',
    );
  return formatLineage(report.vaultFormatLineage);
}
