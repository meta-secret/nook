# Vault Schema Versioning

## Overview

**Status:** Implemented
**Related:** [vault-event-log.md](../../../../nook-event-log/.cortex/docs/architecture/vault-event-log.md)

## Decision

The immutable event log is the vault source of truth. Projection YAML is a
derived, browser-local cache and is never imported as an event source.

This vault-specific contract follows the repository-wide
[domain API integrity rule](../../../../../../.meta-cortex/teams/dev-team/docs/programming/domain-api-integrity.md).

## Version axes

The Nook product, each versioned package and each independently persisted
or transmitted schema have separate SemVer numbers. The Rust owner of a
schema declares its semantic version alongside the identifier used by
readers to select the correct decoding rules. Existing records keep their
stored identifiers and signed bytes.

- **App semver**
  - **Current value:** Release tag
  - **Owned by:** CI and deployment workflows
- **Crate or web package version**
  - **Current value:** The version declared by that package or inherited
    from its Cargo workspace. A package can omit a version where its
    package format permits it.
  - **Owned by:** The package manifest or the workspace declaration it uses.
- **Simple browser storage generation**
  - **Writer target:** The compiled Simple WASM selects a named format.
    Its lineage lists supported predecessors through that target.
  - **Owned by:** `nook-core` defines the format and transition, and
    `nook-wasm` stages and activates it in IndexedDB.
- **Projection `schema_version`**
  - **Current value:** `1`
  - **Owned by:** `nook-core` `vault_format.rs`
- **Vault event `schema_version`**
  - **Current value:** `3`
  - **Owned by:** `nook-event-log` `event.rs`
- **Identity event and local identity keyring**
  - Each has its own writer version and its own Rust owner. The current
    writers both report version `1`. Changing one does not change the other.

Current builds write event schema `3` and read schemas `2` and `3`. Schema `3`
adds checkpoint replacement fields, so schema-2 readers reject those events
before persistence. Other unsupported versions fail with an actionable error.
These readers verify each signature over the canonical event body under its
recorded schema.

## Choosing a schema version

Apply SemVer to the supported reader and writer contract for this one
durable representation. Use the highest bump required by that change.

- **Major** breaks a supported reader or writer. A migration can preserve
  the user’s data while the target format still requires a major schema
  bump. A changed field meaning that causes old clients to overwrite valid
  data is a breaking change.
- **Minor** adds information while preserving supported reads and writes.
  For an optional field, verify new readers accept its absence and old
  writers preserve its meaning when saving a record.
- **Patch** clarifies the contract or corrects a compatible inconsistency
  while preserving supported behavior.

The owner declares each association explicitly. An integer discriminator
or named browser layout may stay fixed while its semantic version advances.
Never calculate a semantic version from the discriminator, generation
order, product tag, package version or manifest envelope version.

## Storage contract

- Vault creation writes the genesis event directly.
- Providers store immutable signed events.
- IndexedDB stores events, outbox entries, projection metadata, and the local
  projection cache in their designated object stores.
- Projection cache bytes are never treated as authoritative sync input.
- `store_id` mismatches are hard errors.

## Choosing a release version

A stable production tag has three numeric components, `vMAJOR.MINOR.PATCH`.
Choose the highest bump required by the change to the supported user-facing
contract. Reset lower components to zero when a higher component increases.
A prerelease suffix qualifies a candidate for a three-part release.

- **Patch** fixes behavior within the existing contract. A rendering fix or
  a compatible internal refactor can ship as a patch.
- **Minor** adds compatible user-facing functionality.
- **Major** breaks a supported promise. For example, removing a supported
  public integration endpoint can justify a major release while every
  persisted schema and browser generation stays the same.

Choose the product bump, each package version and each durable format
independently. A change to any one of these calls for a change to another
only when that other contract changes. For a migration, assess its
user-visible effect under the same patch, minor and major rules. Decide
whether local data needs conversion by comparing its format to the target
supported by the selected build.

Simple `v3.0.1` and `v3.1.0` both target the original browser vault
format. Their catalog entries both report `["baseline"]`. A populated
baseline vault opens in either release without conversion. The release
picker uses lineage from the shipped WASM and the pinned baseline record
to identify format transitions. See [Simple Vault release compatibility](../../../../../.cortex/docs/spec/simple-vault-migration.md).

Release tags are immutable. A rollback deploys the chosen commit under a
new release tag.

## Reading a release inventory

The checked-in [release-manifest.json](../../../../../../release-manifest.json)
inventories versions for its source tree. Its integer `manifestVersion`
(currently `1`) identifies the JSON envelope. Each object under `schemas` pairs the emitted integer
`wireVersion` with the contract’s SemVer string `version`. Reader support
and migration preconditions remain part of the owning format contract.

- **Vault event.** `schemas.vaultEvent` initially pairs wire discriminator
  `3` with contract version `3.0.0`. The current reader also accepts wire
  discriminator `2`.
- **Other writer schemas.** `schemas.vaultProjection`,
  `schemas.identityEvent` and `schemas.localIdentityKeyring` each
  initially pair discriminator `1` with contract version `1.0.0`.
  Each contract can advance independently.
- **Browser layout.** The tagged build reports its compiled target in
  `simple.vaultSchema`. Its initial declared associations are format
  `baseline` with version `1.0.0` and format `isolated` with version
  `2.0.0`. The ordered IDs in `simple.vaultFormatLineage` still identify
  the predecessor chain. An older artifact without a semantic version
  declaration supplies no evidence of that version.
- **Package versions** cover the Cargo workspace members in
  `nook-app/nook-platform` and the `package.json` files at the root of
  `nook-app/nook-web` and in its immediate child directories. Each entry
  names its source manifest. `packages.rust` reports the resolved Cargo
  version, including workspace inheritance. A `packages.web` entry omits
  `version` when its package manifest omits it.
  A future native or mobile package can join the inventory once it has an
  owning manifest and a mapping for its package format.
- **Release identity** binds that source inventory to an exact production
  `product.tag` and the full source Git commit SHA in `product.commit` in the published
  `nook-release-manifest.json` asset. Package versions may stay fixed
  across several builds. The asset’s `simple.vaultFormatLineage` records
  the browser format reported by the shipped WASM. The release catalog’s
  archive digest identifies the retained bytes.
- **Historical releases** retain the artifacts they originally published.
  Use the inventory asset for tags published through the new workflow.
  See the [production release workflow](../../../../../../.cortex/teams/sre/workflows/ci-pipeline.md#production-release-strategy).

### Recent schema changes

Each of the four writer schemas and the compiled Simple browser schema
has its own `changes` list. Each entry records the schema’s semantic
`version` and a human-readable `summary`. Start with the current version
and keep up to two preceding entries in descending semantic-version
order. Each version appears once. When only the initial
contract is documented, publish its single entry. An earlier wire ID
alone cannot establish an earlier semantic version or its change summary.

- Describe what changed for a reader or writer. When the change affects a
  persisted enum, name the enum and affected variant in the summary and
  comment on the changed definition in the owning Rust source. Explain
  what an older reader or writer would do with the new representation.
- Keep the complete supported sequence of Rust migration steps when older
  notes fall outside the three-entry window. The summary list is for
  people inspecting a build. Execution uses the compiled migration chain.
- A compatible semantic change can add a note while keeping the same
  discriminator and stored representation. Opening such a vault requires
  no physical data migration.

### Finding a persisted enum change

The Rust owners retain the full schema histories in their crate’s
`format-history/` directory. The event log owns `vault-event.json` and
`identity-event.json`, core owns `vault-projection.json` and
`browser-vault.json`, and auth2 owns `local-identity-keyring.json`.
The published manifest projects recent summaries from these records.
Older enum entries remain available to debug archived data.

1. Add an entry to the affected schema’s source history at its explicit
   SemVer. For a persisted enum change, name the type and affected variants,
   record `operation`, `before` and `after` to explain the old and new
   encoding or interpretation,
   and comment at the Rust definition. Label an initial observation as
   baseline when evidence for a prior change is unavailable.
2. To find changes to the signed `VaultOperation::EpochCheckpoint`
   variant, run the following from the repository root.

   ```sh
   jq '.[] | select(any(.enumChanges[]; .enumType == "VaultOperation" and (.variants | index("EpochCheckpoint"))))' \
     nook-app/nook-platform/nook-event-log/format-history/vault-event.json
   ```

3. Compare the record with the source diff. The wire-3 checkpoint change
   is visible in `ce40f9133`: wire 2 could omit `rotated_meta_records`
   to retain existing metadata, while wire 3 requires an explicit
   replacement. An empty replacement array clears the prior metadata.
   The recorded transition supplies no semantic version for older release
   artifacts that shipped without a declaration.

   ```sh
   git log -S 'rotated_meta_records' -- nook-app/nook-platform/nook-event-log/src/event.rs
   git show ce40f9133 -- nook-app/nook-platform/nook-event-log/src/event.rs
   ```

### Reading the packaged release manifest

For a new tagged Simple build, packaging adds the exact product tag,
source commit and compiled vault format lineage to the source inventory.
It writes the result to `release-manifest.json` in the root of the Simple
distribution before creating `nook-simple-site.tar.gz`. The GitHub Release
asset `nook-release-manifest.json` contains those same bytes.

- **Inspect an unpacked build.** Read `./release-manifest.json` alongside
  the application files. Decode the JSON and check `manifestVersion`
  before reading `product.tag`, `product.commit`, or the package and
  schema versions. This works offline.
- **Integrate a native client.** Package that file as a local resource
  with the application whose release it describes. Read the bundled bytes
  using the same JSON parser. If the file is missing or unsupported, report
  release metadata as unavailable. The version lookup uses the installed
  package as its only source.
- **Inspect an older archive.** Simple `v3.0.1` and `v3.1.0` shipped
  before the bundled release manifest. Use their original release metadata
  when inspecting them.

## Changing a durable contract

Version an independently persisted or transmitted representation at its
owning Rust boundary. Browser storage layout, keyring records, projection
documents, signed events and provider messages can have distinct contracts.
Keep a component on its current format while its supported readers and
writers preserve the contract. Ordinary UI state and private Rust types
need no durable version of their own.

1. Identify the supported readers and writers, including deployed older
   versions. For an added optional field, check that new readers accept its
   absence and that older writers preserve its meaning when updating data.
   A reader that ignores a new field can still lose it on the next save.
2. A changed field meaning, incompatible encoding or newly required field
   needs an explicit format boundary when supported clients would otherwise
   misread or overwrite data. Put discriminators, decoding rules and
   conversions in the owning Rust crate. For a new browser generation,
   extend the Rust predecessor chain and expose the compiled writer target
   through the existing WASM boundary.
3. Define the admitted source versions, the transformation, what must
   survive, and how an unsupported or corrupt input fails before writes.
   For a required browser migration, obtain consent, stage the target
   separately and verify it before activation. Preserve access to the
   original vault under the supported recovery contract.
4. Cover each supported source with Rust unit tests and representative
   stored fixtures. Exercise old-reader and old-writer behavior for
   additive changes, preserved values and signed bytes for migrations, and
   rejection of unsupported inputs. Test interrupted staging and retry at
   the storage boundary. See the [migration proof and verification boundary](../../../../../.cortex/docs/spec/simple-vault-migration.md#preservation-condition).
