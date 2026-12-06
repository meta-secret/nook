import { isSemanticVersion } from '../../nook-app/nook-web/nook-web-shared/config/simple-release-tag.ts';
import { list, object, text } from './simple-release-catalog.ts';

/** Rust owns SemVer order and the permanent history. Keep its full note payload in the bundle. */
export function checkedSchemaHistory(schema: Record<string, unknown>) {
  const version = text(schema.version);
  const changes = list(schema.changes).map(object);
  if (
    !isSemanticVersion(version) ||
    !changes.length ||
    changes.length > 3 ||
    changes[0]?.version !== version
  )
    throw new Error(
      'Expected one to three schema changes starting at the current semantic version',
    );
  const versions = new Set<string>();
  for (const change of changes) {
    const revision = text(change.version);
    if (
      !isSemanticVersion(revision) ||
      versions.has(revision) ||
      !text(change.summary).trim()
    )
      throw new Error('Invalid schema change version or summary');
    versions.add(revision);
    list(change.enumChanges);
  }
  return { version, changes };
}
