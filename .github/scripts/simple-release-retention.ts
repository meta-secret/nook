import { isDeepStrictEqual } from 'node:util';
import {
  catalogEntry,
  list,
  readObject,
  text,
  type CatalogEntry,
} from './simple-release-catalog.ts';

export enum PreviousDeploymentKind {
  Original = 'original',
  Catalog = 'catalog',
}
type PreviousCatalog =
  | { kind: PreviousDeploymentKind.Original }
  | { kind: PreviousDeploymentKind.Catalog; releases: readonly CatalogEntry[] };

function validDigest(value: unknown): boolean {
  return typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
}

function entries(file: string): readonly CatalogEntry[] {
  return list(readObject(file).releases).map(catalogEntry);
}

export function verifyRetention(
  active: { tag: string; commit: string },
  previous: PreviousCatalog,
  candidate: readonly CatalogEntry[],
): void {
  const baseline = candidate.find(
    (entry) => entry.tag === 'v3.0.1' && entry.path === '/simple/',
  );
  if (!baseline || !validDigest(baseline.sourceSha256))
    throw new Error('Missing production baseline digest');
  if (previous.kind === PreviousDeploymentKind.Original) {
    if (active.tag !== baseline.tag || active.commit !== baseline.commit)
      throw new Error(
        'Deployed release catalog is missing after the first cutover',
      );
    return;
  }
  if (
    !previous.releases.some(
      (entry) => entry.tag === active.tag && entry.commit === active.commit,
    )
  )
    throw new Error('Deployed catalog does not match its active release');
  for (const published of previous.releases) {
    const next = candidate.find((entry) => entry.tag === published.tag);
    if (
      !next ||
      next.commit !== published.commit ||
      next.path !== published.path ||
      next.sourceSha256 !== published.sourceSha256 ||
      (published.releasedAt && next.releasedAt !== published.releasedAt) ||
      (published.vaultCapabilityEvidence &&
        !isDeepStrictEqual(
          published.vaultCapabilityEvidence,
          next.vaultCapabilityEvidence,
        )) ||
      (published.vaultCapabilities &&
        !isDeepStrictEqual(
          published.vaultCapabilities,
          next.vaultCapabilities,
        )) ||
      (published.vaultFormatLineage &&
        JSON.stringify(next.vaultFormatLineage) !==
          JSON.stringify(published.vaultFormatLineage))
    )
      throw new Error(
        `Candidate omits or changes published Simple release ${published.tag}`,
      );
    if (!validDigest(published.sourceSha256))
      throw new Error(
        `Missing source digest for published Simple release ${published.tag}`,
      );
  }
}

if (import.meta.main) {
  const [status, metadataFile, previousFile, candidateFile] =
    process.argv.slice(2);
  if (
    !metadataFile ||
    !previousFile ||
    !candidateFile ||
    (status !== '200' && status !== '404')
  )
    throw new Error('Could not read the active production release catalog');
  const metadata = readObject(metadataFile);
  const prior: PreviousCatalog =
    status === '404'
      ? { kind: PreviousDeploymentKind.Original }
      : {
          kind: PreviousDeploymentKind.Catalog,
          releases: entries(previousFile),
        };
  verifyRetention(
    { tag: text(metadata.tag), commit: text(metadata.commit) },
    prior,
    entries(candidateFile),
  );
}
