import { isSemanticVersion } from '../../nook-app/nook-web/nook-web-shared/config/simple-release-tag.ts';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { formatLineage, object, text } from './simple-release-catalog.ts';

interface SimpleFormat {
  readonly vaultFormatLineage: readonly string[];
  readonly vaultSchema?: { readonly format: string; readonly version: string };
}

/** Historical releases may predate the format report. Never run their JS during staging. */
export function archivedFormat(
  directory: string,
  shell: string,
): SimpleFormat | false {
  const file = join(directory, 'simple-vault-format.json');
  const marker = shell.match(
    /<meta name="nook-vault-format" content="([0-9a-f]{64})">/,
  );
  if (!existsSync(file) && !shell.includes('name="nook-vault-format"'))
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
  const vaultFormatLineage = formatLineage(report.vaultFormatLineage);
  if (!('vaultSchema' in report)) return { vaultFormatLineage };
  const schema = object(report.vaultSchema);
  const format = text(schema.format);
  const version = text(schema.version);
  if (format !== vaultFormatLineage.at(-1) || !isSemanticVersion(version))
    throw new Error('Invalid compiled vault schema identity');
  return { vaultFormatLineage, vaultSchema: { format, version } };
}

export function currentFormat(
  directory: string,
  shell: string,
): Required<SimpleFormat> {
  const report = archivedFormat(directory, shell);
  if (!report || !report.vaultSchema)
    throw new Error(
      'Current Simple build requires its compiled vault schema version',
    );
  return {
    vaultFormatLineage: report.vaultFormatLineage,
    vaultSchema: report.vaultSchema,
  };
}
