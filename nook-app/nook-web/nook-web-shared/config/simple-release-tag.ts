const versionPattern =
  /^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;
const largestComponent = "18446744073709551615";

/** Use the same identifier syntax and numeric range as Rust's semver crate. */
function versionParts(version: string): RegExpExecArray | false {
  const match = versionPattern.exec(version);
  if (!match || match[0] !== version) return false;
  const [, major, minor, patch, prerelease] = match;
  for (const part of [major, minor, patch]) {
    if (
      !part ||
      part.length > largestComponent.length ||
      (part.length === largestComponent.length && part > largestComponent)
    )
      return false;
  }
  if (prerelease?.split(".").some((id) => /^0[0-9]+$/.test(id))) return false;
  return match;
}

export function isSemanticVersion(version: string): boolean {
  return Boolean(versionParts(version));
}

/** Browser routing also requires the product's release prefix and supported baseline. */
export function isSimpleReleaseTag(tagName: string): boolean {
  if (!tagName.startsWith("v")) return false;
  const match = versionParts(tagName.slice(1));
  if (!match) return false;
  const [, major, minor, patch, prerelease] = match;
  if (major === "0" || major === "1" || major === "2") return false;
  return !(
    major === "3" &&
    minor === "0" &&
    (patch === "0" || (patch === "1" && prerelease))
  );
}
