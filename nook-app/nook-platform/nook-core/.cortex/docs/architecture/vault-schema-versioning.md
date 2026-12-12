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
  - Both wire discriminators remain `1`. Each writer has its own SemVer.
    The `IdentityEvent` writer uses `2.0.0` for the
    [signed site hints](../../../../nook-event-log/.cortex/docs/architecture/identity-control-log.md#site-hints-on-identity-events).
    The `LocalIdentityKeyring` writer stays at `1.0.0`.
- **Persisted object revision**
  - Each registered struct or enum has its own `ObjectId` and `ObjectVersion`.
    For example, `VaultOperationV1` represents revision `1.0.0` of
    `vault-operation` in both supported vault event schemas.

Current builds write event schema `3` and read schemas `2` and `3`. Schema `3`
adds checkpoint replacement fields, so schema-2 readers reject those events
before persistence. Other unsupported versions fail with an actionable error.
These readers verify each signature over the canonical event body under its
recorded schema.

## Migrating one persisted object

Convert only values whose decoded revision differs from their target.
A parent at its current revision can still contain a child that needs
conversion.

- Each registered object has its own Rust enum of supported revisions.
  For example, `VaultOperationVersions` has one variant,
  `V1(VaultOperationV1)`.
  The variant binds the revision to its concrete payload type.
- The reader selects the concrete type from the wire discriminator
  or the field's declared format. It wraps each vault operation in
  `VaultOperationVersions::V1` in memory. It preserves the original signed
  bytes and wire discriminator.
- The family's `into_current()` method returns the payload type declared
  by `VersionFamily::Current`. It calls `migrate` with the decoded revision
  and the family's `CURRENT` revision. Then `into_payload` resolves nested
  objects even if `migrate` returned the original parent.

The [migration tests](../../../../nook-app-common/src/versioned.rs) use
a `ProfileV1` fixture whose `mode` field accepts either revision of
`ModeVersions`. Only the mode changes. The profile and its `LabelV1`
field stay at V1. The first fragment tests a rejected parent migration.
The second comes from `ProfileVersions::into_payload`.

```rust
// Prohibited. The profile has no V2 representation.
let upgrade = Migration {
    from: ObjectVersion::V1_0_0,
    to: ObjectVersion::V2_0_0,
};
assert_eq!(
    profile.migrate(upgrade),
    Err(MigrationError::Unsupported(upgrade))
);

// Required. Convert the mode using its own revision.
let from = mode.version();
let mode = mode.migrate(Migration {
    from,
    to: ModeVersions::CURRENT,
})?;
```

The fixture converts `ModeV1::Offline` to `ModeV2` with `Location::Local`.
A source that disagrees with the decoded variant fails with `SourceMismatch`.
An unsupported conversion fails with `Unsupported`. Returning a variant
other than the requested target fails with `TargetMismatch`.

### Reading an identity event

Of the 29 registered objects, only `identity-event` moves from
`1.0.0` to `2.0.0` for site hints. The two new enums,
`IdentityProvenanceV1` and `CreationRpIdV1`, each start at `1.0.0`.
The signed body keeps its original schema. After checking that schema,
`IdentityEvent::parse_storage_bytes` selects the envelope revision
by the presence of `provenance`.

- **Absent field.** The reader decodes the flattened body and signature
  as `IdentityEventVersions::V1(IdentityEventV1)`. Calling `into_current()`
  produces `IdentityEventV2` with `IdentityProvenance::Unrecorded`.
  The migration preserves the event ID, body and signature. It never
  infers the creation site from the browser reading the event.
  The writer omits unrecorded provenance, so V1 events need no rewrite.
- **Present field.** The reader requires `IdentityProvenance::Recorded`
  to construct `IdentityEventVersions::V2(IdentityEventV2)`. It rejects
  an explicit `Unrecorded` state, null or malformed evidence.
  Only `Recorded` carries a second actor signature. It covers the
  purpose, event ID, origin, relying party ID state and encrypted
  platform reports. Readers verify this signature before using the
  hints. The hints confer no access.

The family rejects a V2-to-V1 downgrade. Older writers can verify the
original event but drop its hints when they serialize it again. This
loss explains the major writer version change.

### Adding a revision

1. Keep the old concrete type and its decoder. Add a concrete type
   for the new shape and a variant carrying it in the object's enum.
2. Implement the supported conversions in the family's `convert` method.
   Keep historical fields bound to the revisions their wire format admits.
   If a field accepts only V1, writing V2 there also changes the parent's
   contract.
3. Set `Current` to the new payload type. Register that type once under
   the existing object ID. Verify each supported source with a stored
   fixture and check that unrelated fields retain their values.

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
- **Identity event.** `schemas.identityEvent` retains discriminator `1`
  as the contract advances from `1.0.0` to `2.0.0`.
- **Projection and keyring.** `schemas.vaultProjection` and
  `schemas.localIdentityKeyring` each pair discriminator `1` with
  contract version `1.0.0`. Each contract can advance independently.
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

### Schema change history

Each of the four writer schemas and the compiled Simple browser schema
has its own complete `changes` list. Each entry records the schema’s
semantic `version` and a human-readable `summary`. Keep earlier entries
when adding a new version. A compact display may select the latest three
entries from the complete list. When only the initial
contract is documented, publish its single entry. An earlier wire ID
alone cannot establish an earlier semantic version or its change summary.

- Describe what changed for a reader or writer. When the change affects a
  persisted enum, name the enum and affected variant in the summary and
  comment on the changed definition in the owning Rust source. Explain
  what an older reader or writer would do with the new representation.
- Keep the complete supported sequence of Rust migration steps when older
  notes fall outside a compact display. The summary list is for
  people inspecting a build. Execution uses the compiled migration chain,
  independently of the length of the change history.
- A compatible semantic change can add a note while keeping the same
  discriminator and stored representation. Opening such a vault requires
  no physical data migration.

### Auditing versioned structs and enums

Implement `nook_app_common::Versioned` on the current concrete struct
or enum. Declare its stable ID and version. Each crate lists its types
through `VersionedTypes::all()` using `<T as Versioned>::descriptor()`.
Listing a nonconforming type fails Rust compilation.

The registry compares these lists with the implementations that Rustdoc
finds, including private types the application never constructs.
An omitted implementation, an extra registration or a duplicate ID
fails the check.
The separate coverage check follows
durable types reachable from the four writer schemas and the browser
layout. It requires registration for persisted enums in that scope.
Ordinary transient structs acquire no automatic version. Wire descriptors
reflect Serde structure or an explicit adapter for a custom encoding.

- Supply the authored chronological change history at
  `tools/format-registry/history/<id>.json`. Pair its current entry with
  the owner’s `Versioned::VERSION`. The aggregate
  `tools/format-registry/history.json` contains `schemaVersion: 1` and
  `objects` sorted by stable ID. An object’s revisions run oldest first.
  They record the kind, Rust type, affected formats, semantic version,
  wire descriptor, predecessor and reason for the change. The release
  manifest embeds the complete snapshot under `formatRegistry`.
- Discovery checks concrete Rust paths such as
  `nook_event_log::event::VaultOperationV1`. When Rustdoc identifies that
  type as the current payload of `VaultOperationVersions` at `1.0.0`,
  the archive uses the original path `nook_event_log::event::VaultOperation`.
  This preserves the existing descriptor and nested references.
- For a new ID, append an addition. For a retired ID, retain its history
  and append a retirement tombstone with a null `wire` descriptor. For an
  ID rename, link the retirement’s `renamedTo` to the addition’s ID and
  the addition’s `renamedFrom` back to the retired ID. A persisted enum variant rename changes its
  owner’s wire descriptor and version. A Rust spelling change can retain
  the stable ID, but changes to recorded type metadata must be declared.
- Compare compiled descriptions against a trusted snapshot from an earlier
  revision. Unchanged objects keep the same histories, and the previous
  history must remain an exact prefix. A change in interpretation may
  leave the wire shape unchanged. The author must describe the changed
  meaning and choose its compatibility bump.

### Comparing against a previous snapshot

1. Obtain `tools/format-registry/history.json` from the trusted base revision.
   Local manifest tasks use the merge base with `origin/main` by default.
   The PR workflow uses its event’s exact base SHA. The release workflow
   reads `formatRegistry` from the preceding stable release’s manifest
   after verifying the asset digest, tag and commit. It compares that
   published prefix in read-only `check --released-prefix` mode. For missing prior
   history the workflow passes `--bootstrap` only at the pinned pre-registry
   boundary, `v3.1.0` at `effde22148c1c329fbb377b0c5155fbf7c0b2a04`.
   The raw Cargo command trusts its supplied base. Its initial observations
   describe the first registry-bearing checkout.
2. From the repository root, run the compiled audit with the previous
   snapshot in a separate file. This example uses `previous-history.json`
   for that file.

   ```sh
   cargo run --locked --manifest-path tools/format-registry/Cargo.toml \
     --bin nook-format-registry -- check --previous previous-history.json \
     --snapshot tools/format-registry/history.json
   ```

3. After editing a declaration and explaining its change at the owner,
   use `update` in place of `check`. Review the resulting JSON diff and
   run `check` before committing. The deterministic update carries the
   unmodified history forward. Capture each changed descriptor while that
   revision is compiled. When introducing several revisions together, record
   the captured predecessor’s `descriptorSha256` in its successor’s
   `previousDescriptorSha256`. The source check rejects an unbound
   intermediate descriptor.
   Use `task release:manifest:write` and
   `task release:manifest:check` to rebuild and verify the release inventory.

### Finding a persisted enum change

To inspect a packaged object’s full revisions offline, query its stable
ID in the unpacked Simple distribution. The initial `vault-operation`
type declaration is `1.0.0`. Its baseline notes cite the earlier checkpoint
change in the enclosing vault-event schema, whose contract is `3.0.0`.

```sh
jq --arg id 'vault-operation' '.formatRegistry.objects[] | select(.id == $id) | .history' release-manifest.json
```

The Rust owners retain the full schema histories in their crate’s
`format-history/` directory. The event log owns `vault-event.json` and
`identity-event.json`, core owns `vault-projection.json` and
`browser-vault.json`, and auth2 owns `local-identity-keyring.json`.
A release includes the complete recorded enum history. A reader may show
the latest three changes in a compact view. Older entries remain available
in the packaged history for offline debugging.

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
