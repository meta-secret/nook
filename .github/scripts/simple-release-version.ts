const tag =
  /^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;
const largestComponent = '18446744073709551615';

/** Match nook-core's semver::Version representation and its first supported release. */
export function requireSimpleRelease(tagName: string): void {
  const match = tag.exec(tagName);
  if (!match)
    throw new Error('Invalid Simple semantic release tag: ' + tagName);
  const [, major, minor, patch, prerelease] = match;
  for (const part of [major, minor, patch]) {
    if (
      !part ||
      part.length > largestComponent.length ||
      (part.length === largestComponent.length && part > largestComponent)
    )
      throw new Error(
        'Simple release version component exceeds u64: ' + tagName,
      );
  }
  if (prerelease?.split('.').some((identifier) => /^0[0-9]+$/.test(identifier)))
    throw new Error(
      'Leading zero in numeric prerelease identifier: ' + tagName,
    );
  if (
    Number(major) < 3 ||
    (major === '3' &&
      minor === '0' &&
      (patch === '0' || (patch === '1' && prerelease)))
  )
    throw new Error('Simple releases start at v3.0.1: ' + tagName);
}

if (import.meta.main) {
  const tags = process.argv.slice(2);
  if (!tags.length) throw new Error('Expected a Simple release tag');
  tags.forEach(requireSimpleRelease);
}
