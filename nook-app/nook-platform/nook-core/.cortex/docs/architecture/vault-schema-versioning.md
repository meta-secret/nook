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

The product, each package and each writer format have separate
semantic versions. Each registered struct or enum declares its own
`ObjectVersion`. Keep the signed body schema, protocol versions and
vault save counter distinct from this value.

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
  - `nook-core` reads versions `1` and `2`. It writes version `2` by
    default. [In-place baseline saves](#saving-a-projection-in-place)
    preserve an existing V1 projection for schema-1 readers.
- **Vault event `schema_version`**
  - **Current value:** `3`
  - **Owned by:** `nook-event-log` `event.rs`
- **Identity event**
  - The signed body keeps `schema_version: 1`. The enclosing event
    has `version: 2` for the [signed site hints](../../../../nook-event-log/.cortex/docs/architecture/identity-control-log.md#site-hints-on-identity-events).
- **Local identity keyring**
  - Version `2` stores each `wrappedAppKey` with its own integer
    version. The reader also accepts version `1` with untagged keys.
    Version-1 readers reject version 2. Browsing releases leaves
    the stored envelope untouched.
- **Persisted object version**
  - The `vault-operation` family owns a stable `ObjectId`.
    Its concrete enum `VaultOperationV1` has version `1` in both
    supported vault event schemas.

Current builds write vault event schema `3` and read schemas `2` and
`3`. Schema `3` adds checkpoint replacement fields, so schema-2
readers reject those events before persistence. Other unsupported
versions fail with an actionable error.
These readers verify each signature over the canonical event body under its
recorded schema.

## Migrating one persisted object

Each persisted struct or enum that can evolve independently must own
its version. Compare the stored value with the target of its own family.
A current parent can hold older children. Upgrading one child leaves
siblings at their own versions.

### Rules for persisted types

Apply these rules to independently stored objects, including private
types, encrypted records, caches and provider checkpoints. Follow
[package ownership](../../../../../.cortex/docs/architecture/packages.md#persisted-type-ownership)
to the Rust crate that reads and writes each type.

1. **Declare the version once.** Give each payload a concrete name
   such as `FooV1`. Its `Versioned` implementation declares
   `const VERSION: ObjectVersion = ObjectVersion::new(1);` and
   `type Family = FooVersions;`. The family owns one stable ID
   and one variant for each supported payload.
2. **Use the family enum as the version list.** Declare variants in
   increasing order. Match them exhaustively in `version()`. Set
   `VersionFamily::Current` to the last payload. Use `Current<FooVersions>`
   in application code. Keep each `From` conversion beside its types.
   For explicit migrations, `advance()` uses `.upgrade()` to reach
   the next variant and leaves the current variant unchanged. A family
   with one variant uses the default `advance()`. Never duplicate the
   list in marker types.
3. **Store each child with its own tag.** Use `Nested<FooVersions>` in
   parent fields, including inside collections. `Nested<F>` stores
   `ObjectVersion` and the family enum in two private tuple fields.
   `From<F>` computes the tag with `family.version()` so callers cannot
   supply a mismatched tag. `Nested::new` delegates to `From<F>` to
   help Rust infer the type. The derived `Serialize` preserves the
   `[version, payload]` wire format.

   A derived `Deserialize` cannot use the first element to choose the
   second element's type. The [custom reader](../../../../nook-app-common/src/versioned/nested.rs)
   requires exactly two elements. It uses `ReadNested::CURRENT_VARIANT`
   for the current version and the constructors in `read_older()` for
   older versions. The shared reader rejects unknown tags, including
   gaps and future versions, before consuming the payload. It decodes
   the matching type directly from the stream. Never guess a version
   from the shape or buffer the payload in a generic JSON value.
4. **Resolve every decoded variant.** Each family implements
   `fn curr(self) -> Current<Self>`. Match the variants exhaustively
   and apply typed upgrades directly. Resolve each nested child with
   `.curr()` even when the parent is current. Calling `.curr()` on
   `Nested<F>` returns `Current<F>`. Reject malformed storage during decoding.
   Never use a migration loop, error, panic or fallback in `curr()`.
5. **Keep frozen encodings explicit.** Never pin a new independent field
   to `FooV1` or the moving `Current<FooVersions>` alias. Use a concrete
   type directly only where a frozen wire contract fixes its shape.
   Isolate that codec, document which bytes must survive and test it
   against stored fixtures.
6. **Register the family.** Add its stable ID, current descriptor and
   [history](#auditing-versioned-structs-and-enums) at the first version.
   Exercise real storage reads and writes. Test mixed versions when
   children can advance independently. Verify unaffected values, invalid
   tags, source mismatches and unsupported destinations.

### Validating an object version

[`ObjectVersion`](../../../../nook-app-common/src/versioned.rs) wraps
`NonZeroU32`. It guarantees a positive number. The family enum defines
which numbers it supports. For a family with versions
1, 2 and 4, `ObjectVersion::try_from(3_u32)` succeeds but a migration to
version 3 fails with `Unsupported`.

- Declare `VERSION` with a direct call such as `ObjectVersion::new(1)`.
  Use a positive decimal literal without a suffix. Zero fails during
  constant evaluation. The registry rejects expressions such as `1 + 1`.
- Rustdoc omits the constructor argument. The registry checks the
  compiler-resolved type and reads the literal from the declaration's
  source span. It checks the payload name against the declared version.
- At a boundary that supplies a raw `u32`, use
  `ObjectVersion::try_from(raw)` and handle invalid input.
- Use `ObjectVersion` for `VERSION`, `CURRENT`, family lookups,
  descriptors, both `Migration` endpoints and all version fields in
  `MigrationError`. Use `.get()` only where the underlying number
  is required, such as a fixed integer codec or a constant comparison.
- Serde encodes the value transparently as the same positive integer.
  Existing tags, signed bytes and archive entries need no rewrite.

### Distinguishing storage from protocol fields

- **Local records.** Register the persisted object. For example,
  `SecretSearchCatalog` groups entries in memory. The encrypted
  `SecretSearchCatalogBucket` is the persisted unit.
- **Existing encodings.** Map the original wire tag to the concrete
  type's `ObjectVersion`. V1 search buckets keep their `u8` field.
  The sealed GitHub discovery checkpoint keeps its string tag `"V1"`.
  Registering these families requires no rewrite.
- **Versioned storage keys.** The [local identity directory](../../../../.cortex/docs/architecture/identity-vault-architecture.md#local-directory-phase)
  uses `identity_directory_v1` to select `IdentityDirectoryV1`. Preserve
  the original JSON without adding a tag. The directory's format stays
  independent of the protected keyring's envelope version.
- **Pending operations.** The [browser transaction records](../../../../.cortex/docs/architecture/identity-vault-architecture.md#pending-identity-operations)
  use their existing keys to select the active payload. Tagged states
  inside these records belong to the enclosing format. A scalar list
  alone does not establish an independent versioned object.
- **Shared protocols.** The S3 placement record in `S3PlacementClaim`,
  the inventory `Pointer` and `SegmentWire` use their protocol's wire
  versions. Sentinel exchanges also use their own protocol rules.
  Handle changes under the corresponding protocol contract.
- **Signed bytes.** Preserve canonical event bodies and
  `SearchCatalogHintBody` under the original signing codec. Migrate a
  separately versioned envelope without changing the signed bytes.
- **Cryptographic choices.** A share algorithm tag or key protection
  selector chooses a cryptographic operation. Never use that choice
  as a migration version.

### Which fields migrate independently?

In the [migration tests](../../../../nook-app-common/src/versioned.rs),
a V1 profile keeps its V1 label while its mode moves from V2 to V4.
The mode enum declares V1, V2 and V4. Adjacent means consecutive
variants. From V1, `curr()` reaches V4 with
`value.upgrade::<ModeV2>().upgrade()`. An explicit migration can stop
at V2. A request for V3 fails.

Adding a version tag to a previously untagged field changes the parent
format. Once a parent accepts a tagged child, the child can advance
independently.

- **[Projection](../../../src/vault/vault_format/vault_yaml.rs).**
  `StoredVaultYamlV2` tags `VaultName`, `VaultStoreIdentity`, `DeviceMode`,
  `VaultType`, `ReplicationType` and `SentinelConfiguration`. Rows in
  `secrets`, `joins` and `sentinel_shares` carry a versioned
  `RecordTypeDeclaration`. Its V2 `Secret` variant tags `SecretType`.
- **[Keyring](../../../../nook-auth2/src/auth/local_identity_keyring.rs).**
  Each `LocalIdentityKeyringV2` entry tags its own `WrappedDeviceIdentity`.
  The upgrade preserves the wrapped key without decrypting it.
- **[Identity event](../../../../nook-event-log/src/identity_control/wire.rs).**
  `IdentityEventV2` tags `IdentityProvenance` when present.
  `IdentityProvenanceV2` tags `CreationRpId` in recorded evidence.

Keep historical decoders and signed event bodies bound to their original
types. Classification also uses the original record shape.
`VaultMetaRecordV1::Secret` still carries `SecretTypeV1`.

### Reading an identity event

The [storage reader](../../../../nook-event-log/.cortex/docs/architecture/identity-control-log.md#reading-an-identity-event-envelope)
can read an `IdentityEventV2` containing `IdentityProvenanceV1`.
The event stays at version `2`. Only provenance upgrades to V2.
Its relying party ID remains at V1. Neither signature needs replacing.

`Nested<F>` implements `AsRef<F>`. In the [mixed-version test](../../../../nook-event-log/src/identity_control/provenance.rs),
`mixed.provenance.as_ref()` borrows the stored family. Call
`mixed.provenance.curr()` to consume the nested value and return
the current payload.

To target a specific version, call `.migrate()` on the owned family.
Both endpoints must be valid `ObjectVersion` values. This example
uses the test's V1 evidence `old`.

```rust
use nook_app_common::{Migration, VersionFamily, Versioned};

// Prohibited. The parent version can differ from the child's.
// let from = IdentityEventV2::VERSION;

// Required. Use the child's version.
let evidence = IdentityProvenanceVersions::V1(old);
let from = evidence.version();
let upgraded = evidence.migrate(Migration {
    from,
    to: IdentityProvenanceV2::VERSION,
})?;
```

`.migrate()` checks the source against the decoded variant and
returns `SourceMismatch` if they differ. Equal versions preserve the
variant. For a higher target, it calls `advance()` one step at a time.
It returns the requested variant, which can be an intermediate version.
A downgrade or unknown destination fails with `Unsupported`.
A step that fails to increase the version returns `TargetMismatch`.

### Adding a version to a nested enum

The [provenance upgrade](../../../../nook-event-log/src/identity_control/provenance.rs)
changes one enum inside `IdentityEventV2`. Its field stays
`Nested<IdentityProvenanceVersions>`.

1. Keep `IdentityProvenanceV1` with the original `CreationRpIdV1`.
   In `IdentityProvenanceV2::Recorded`, give `rp_id` the type
   `Nested<CreationRpIdVersions>`. Extend the family union.

   ```rust
   use nook_app_common::{ObjectVersion, Versioned, VersionedObject};
   use serde::Serialize;

   impl Versioned for IdentityProvenanceV2 {
       type Family = IdentityProvenanceVersions;
       const VERSION: ObjectVersion = ObjectVersion::new(2);
   }

   #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
   #[serde(untagged)]
   pub enum IdentityProvenanceVersions {
       V1(IdentityProvenanceV1),
       V2(IdentityProvenanceV2),
   }
   ```

2. Implement `Deserialize` for each concrete payload. Keep the
   [V1 and V2 readers](../../../../nook-event-log/src/identity_control/provenance/input.rs)
   that require a map with named fields and reject positional arrays.
   The union serializes only its payload. `Nested` supplies the version.
   Give `ReadNested` the V2 constructor and supply V1 in `read_older()`.

   ```rust
   use nook_app_common::{NestedReader, ReadNested};
   use serde::de::SeqAccess;

   impl ReadNested for IdentityProvenanceVersions {
       const CURRENT_VARIANT: fn(Self::Current) -> Self = Self::V2;

       fn read_older<'de, A: SeqAccess<'de>>(
           reader: &mut NestedReader<A, Self>,
       ) -> Result<(), A::Error> {
           reader.variant(Self::V1)
       }
   }
   ```

   A family with one variant supplies only `CURRENT_VARIANT`.
   In `read_older()`, pass each historical constructor directly to
   `reader.variant()` exactly once. Use `?` on all but the final call
   and return its result. With V3 current, the body would be

   ```rust
   reader.variant(Self::V1)?;
   reader.variant(Self::V2)
   ```

   `NestedReader` consumes the payload only when a constructor matches
   the tag. The private `NestedVisitor` rejects unmatched tags before
   consuming the payload.

3. Implement `From<IdentityProvenanceV1> for IdentityProvenanceV2`.
   Wrap the existing relying party ID. Preserve the origin, recipients
   and signature. Keep `Unrecorded` unchanged. Implement `From` for each
   payload into the union.
4. With two versions, share one private conversion between `advance()`
   and `curr()`.

   ```rust
   impl IdentityProvenanceVersions {
       fn into_v2(self) -> IdentityProvenanceV2 {
           match self {
               Self::V1(value) => value.upgrade(),
               Self::V2(value) => value,
           }
       }
   }
   ```

   Keep the stable ID in `impl VersionFamily for IdentityProvenanceVersions`.
   Update these members.

   ```rust
   type Current = IdentityProvenanceV2;

   fn version(&self) -> ObjectVersion {
       match self {
           Self::V1(value) => VersionedObject::version_of(value),
           Self::V2(value) => VersionedObject::version_of(value),
       }
   }

   fn advance(self) -> Self {
       Self::V2(self.into_v2())
   }
   ```

   In `fn curr(self) -> Current<Self>`, match `self.into_v2()`.
   Preserve `Unrecorded`. For `Recorded`, return the evidence with
   `rp_id: Nested::new(rp_id.curr().into())` and all other fields intact.

5. A future V3 adds a V2-to-V3 conversion. Keep the V1-to-V2 step.
   Register `IdentityProvenance::descriptor()` once for the family.
   Update the archive. Round-trip both inputs and verify both signatures,
   the event ID and the unchanged parent version.

### What checks the migration?

- **Compile time.** Exhaustive matches expose missing variants.
  Rust requires `Current` to belong to the family and restricts
  `descriptor()` to that type. The `CURRENT_VARIANT` constructor must
  accept that payload and return the family enum.
  `Versioned::upgrade` requires a `From` conversion within the family.
  Its constant check requires a higher target.
  The constant check in `VersionedObject::version_of` rejects a
  payload newer than `Current`.
- **Registry.** The [declaration audit](#auditing-versioned-structs-and-enums)
  checks increasing variant order and requires `Current` to name the
  final payload. It rejects a separate override of `CURRENT`.
  Between registered payloads it requires a `From`
  conversion for every adjacent pair and rejects all other pairs.
  Multiple variants require an `advance()` override. Nested families
  must implement `ReadNested` and supply each historical constructor
  exactly once in `read_older()`. Rust alone cannot prove adjacency.
- **Storage tests.** Exercise each supported tag and conversion. The
  registry checks declarations. Tests must verify that the methods
  choose the right decoder, preserve the data and reject bad inputs.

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
Never calculate the writer's SemVer from its discriminator, generation
order, product tag, package version or manifest envelope version.

## Storage contract

- Vault creation writes the genesis event directly.
- Providers store immutable signed events.
- IndexedDB stores events, outbox entries, projection metadata, and the local
  projection cache in their designated object stores.
- Projection cache bytes are never treated as authoritative sync input.
- `store_id` mismatches are hard errors.

### Saving a projection in place

Reading a V1 projection resolves its children in memory. The destination
selects the writer. Simple v3.0.1 cannot read a V2 projection.

- **Existing baseline V1.** On an event projection save, check the
  actual stored projection even if the session came from replay.
  For a validated V1 destination with the same `store_id`, serialize
  through the V1 writer. A local label edit also keeps the original
  baseline schema.
- **New, V2 or isolated.** Write V2 for a new projection, an existing
  V2 projection or a save in the isolated generation. Never choose V1
  as a retry after a failed V2 decode.

This choice affects only the projection cache. It preserves the signed
event bytes and leaves the local keyring unchanged. An older release
still requires a compatible keyring.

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
format. Their catalog entries both report `["baseline"]`. Both readers
support keyring envelope V1. A V2 keyring rules out both releases even
on that layout. The release picker checks the observed keyring version
alongside the layout. See [Simple Vault release compatibility](../../../../../.cortex/docs/spec/simple-vault-migration.md).

Release tags are immutable. A rollback deploys the chosen commit under a
new release tag.

## Reading a release inventory

The checked-in [release-manifest.json](../../../../../../release-manifest.json)
inventories versions for its source tree. Its integer `manifestVersion`
(currently `1`) identifies the JSON envelope. Each entry under `schemas`
pairs the current integer `wireVersion` with the writer's SemVer string
`version`. The format owner defines supported reads and any historical
writes that preserve an existing copy.

- **Vault event.** `schemas.vaultEvent` initially pairs wire discriminator
  `3` with contract version `3.0.0`. The current reader also accepts wire
  discriminator `2`.
- **Identity event.** `schemas.identityEvent` reports the signed body's
  discriminator `1`. The writer contract is `2.0.0` and the enclosing
  event carries integer version `2`.
- **Projection and keyring.** `schemas.vaultProjection` and
  `schemas.localIdentityKeyring` each pair discriminator `2` with
  contract version `2.0.0`. Each retains a reader for discriminator `1`.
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

Implement `nook_app_common::Versioned` on each concrete type.
Register the current payload once per family through the owning
crate's `VersionedTypes::all()`. Listing a type without a version
declaration fails Rust compilation.

The registry compares the compiled descriptor with the declarations
Rustdoc finds, including private types the application never constructs.
Each variant must carry one matching payload, such as
`V2(IdentityEventV2)` for version `2`. An omitted family,
an extra registration or a duplicate ID fails the check.

The separate coverage check follows types reachable from the
[durable roots](../../../../../../tools/format-registry/src/discovery.rs).
Include the writer schemas, browser layout and independently stored
records such as the local identity directory, device access profiles,
passkey payloads, encrypted search buckets, GitHub discovery checkpoints
and pending identity operations. Register each new durable root even when
another format cannot reach it. Wire descriptors reflect Serde structure
or an explicit adapter for a custom encoding.

- A nested field refers to the child's stable ID and its
  `[version, payload]` encoding, including inside a container.
  The parent descriptor stays fixed as child versions advance.
- The registry checks the exact parent and child versions allowed in
  `tools/format-registry/src/discovery/frozen.rs`.
  An exception never carries over to a new parent version. The exact
  parent version owns the descriptor for components without independent
  tags. For example, `PendingIdentityReconciliationV2` owns its progress
  states. Give independently evolving children their own families.
- The `identityDirectory` root records the frozen V1 reference from
  `IdentityMember.signing_public_key` to `DeviceSigningPublicKeyV1`.
  Preserve the signing key's existing V1 archive entry and format list.
  This exception applies only to that field of `IdentityDirectoryV1`.
- Supply the chronological change history at
  `tools/format-registry/history/<id>.json`. The archive renders object
  version `2` as `2.0.0` to preserve its established history format.
  Migration code uses `ObjectVersion`. Choose the writer's SemVer
  separately.
- The aggregate `tools/format-registry/history.json` contains
  `schemaVersion: 1` and `objects` sorted by stable ID. Each object's
  history lists the kind, Rust type, affected formats, version, wire
  descriptor, predecessor and reason for each change in order.
  The release manifest embeds the snapshot under `formatRegistry`.
- Discovery checks concrete Rust paths such as
  `nook_event_log::event::VaultOperationV1`. For a verified family
  member at `1.0.0`, the archive keeps the original unsuffixed name
  `nook_event_log::event::VaultOperation`. This preserves the existing
  descriptor and nested references. Later revisions keep their suffix.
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
   Run `task release:manifest:test` for the local registry unit tests.
   Use `task release:manifest:write` and `task release:manifest:check`
   to rebuild and verify the release inventory.

### Finding a persisted enum change

To inspect a packaged object’s full revisions offline, query its stable
ID in the unpacked Simple distribution. The initial `vault-operation`
type declares version `1`. Its archive entry `1.0.0` cites the checkpoint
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
writers preserve the contract. Private types that cross a storage
boundary follow the same rules. Transient UI state needs no durable
version of its own.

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
