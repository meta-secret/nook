import { isSimpleReleaseTag } from '../../nook-app/nook-web/nook-web-shared/config/simple-release-tag.ts';

export function requireSimpleRelease(tagName: string): void {
  if (!isSimpleReleaseTag(tagName))
    throw new Error('Invalid Simple semantic release tag: ' + tagName);
}

if (import.meta.main) {
  const tags = process.argv.slice(2);
  if (!tags.length) throw new Error('Expected a Simple release tag');
  tags.forEach(requireSimpleRelease);
}
