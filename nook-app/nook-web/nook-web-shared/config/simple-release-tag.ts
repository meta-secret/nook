const releaseTag =
  /^v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+[0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*)?$/;
const largestComponent = "18446744073709551615";

/** Browser routing runs before WASM. Match the producer and Rust semver's u64 range. */
export function isSimpleReleaseTag(tagName: string): boolean {
  const match = releaseTag.exec(tagName);
  if (!match || match[0] !== tagName) return false;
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
  if (major === "0" || major === "1" || major === "2") return false;
  return !(
    major === "3" &&
    minor === "0" &&
    (patch === "0" || (patch === "1" && prerelease))
  );
}
