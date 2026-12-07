import { isSemanticVersion } from '../../nook-app/nook-web/nook-web-shared/config/simple-release-tag.ts';
import { checkedSchemaHistory } from './release-schema-history.ts';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import {
  formatLineage,
  object,
  record,
  text,
} from './simple-release-catalog.ts';

interface SimpleFormat {
  readonly vaultCapabilities?: Record<string, unknown>;
  readonly vaultFormatLineage: readonly string[];
  readonly vaultSchema?: {
    readonly format: string;
    readonly version: string;
    readonly changes?: ReturnType<typeof checkedSchemaHistory>['changes'];
  };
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
  const measured = {
    vaultFormatLineage,
    ...(record(report.vaultCapabilities)
      ? { vaultCapabilities: report.vaultCapabilities }
      : {}),
  };
  if (!('vaultSchema' in report)) return measured;
  const schema = object(report.vaultSchema);
  const format = text(schema.format);
  const version = text(schema.version);
  if (!isSemanticVersion(version))
    throw new Error('Invalid compiled vault schema semantic version');
  if (format !== vaultFormatLineage.at(-1))
    throw new Error('Invalid compiled vault schema identity');
  if (!('changes' in schema))
    return { ...measured, vaultSchema: { format, version } };
  return {
    ...measured,
    vaultSchema: { format, ...checkedSchemaHistory(schema) },
  };
}

export function currentFormat(directory: string, shell: string) {
  const report = archivedFormat(directory, shell);
  if (!report || !report.vaultSchema?.changes)
    throw new Error(
      'Current Simple build requires its compiled vault schema version and recent changes',
    );
  if (!report.vaultCapabilities)
    throw new Error(
      'Current Simple build requires its compiled reader capabilities',
    );
  return {
    vaultCapabilities: report.vaultCapabilities,
    vaultFormatLineage: report.vaultFormatLineage,
    vaultSchema: report.vaultSchema,
  };
}
