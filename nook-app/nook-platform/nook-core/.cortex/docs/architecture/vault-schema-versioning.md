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
- **Projection**
  - `nook-core` reads and writes only `StoredVaultYamlVersions::V2`,
    including [in-place saves](#saving-a-projection-in-place).
    Its `data` contains the projection without a `schema_version` field.
- **Vault event `schema_version`**
  - **Current value:** `3`
  - **Owned by:** `nook-event-log` `event.rs`
- **Keyring event**
  - The signed body keeps `schema_version: 1`.
    `KeyringEventVersions::V2` carries `body`, `signature` and
    [`provenance`](../../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md#site-hints-on-keyring-events).
    Both the envelope and its provenance require the `"V2"` tag.
- **Local key store**
  - `LocalKeyStoreVersions::V2` stores `entries` in `data`
    without a second version field. Each `wrappedAppKey` has its
    own tag. [Storage](#reading-and-saving-a-local-key-store) requires
    V2 at both levels.
- **Persisted object version**
  - The `vault-operation` family owns a stable `ObjectId`.
    Its current payload `VaultOperationV2` belongs to signed vault
    schema `3`, as do `VaultEventV2` and `EpochMetadataStateV2`.
    The object numbers add no tags inside the signed body.

## Supported inputs

Ordinary local reads, saves and outgoing replication use current formats.
An active type can still be V1. Reject unsupported data without guessing
its shape, deleting it or trying another reader after a decoding failure.

The [Simple baseline upgrade](../../../../../.cortex/docs/spec/simple-vault-migration.md#preservation-condition)
has a separate input contract. It can convert the v3.6.0 projection,
passkey store and keyring event into existing V2 formats. The target
uses the existing isolated layout. Validate its records with current
readers. [Provider reads](#reading-a-keyring-event) also support the
historical keyring event. Neither path adds a writer variant.

The static review used the 975 Rust sources tracked at `2de8c706c`,
including platform, preflight, tools, tests and fuzz targets.
It distinguished obsolete Nook compatibility code from active external
protocols, import formats, authenticated operations and migration
fixtures. This review supplies no runtime migration evidence.

## Migrating one persisted object

Each persisted struct or enum that can evolve independently must own
its version. Compare the stored value with the target of its own family.
When a contract explicitly supports several versions, a current parent
can hold an older child. Upgrading that child leaves its siblings at
their own versions.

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
2. **Use the family enum as the version list.** Match its variants
   exhaustively in `version()`. Set `VersionFamily::Current` to the
   payload with the highest numeric `VERSION`. Declaration order has
   no effect. Use `Current<FooVersions>` in application code. Keep
   each adjacent `From<Old> for New` beside its concrete payloads.
   In the family’s `advance()`, call `New::from(value)` or `value.into()`
   for one step and leave the current variant unchanged. A family with
   one variant uses the default `advance()`.
3. **Persist the family enum directly.** Use `FooVersions` for roots
   and child fields, including inside collections. Derive `Serialize`
   and `Deserialize` on the enum with
   `#[serde(tag = "version", content = "data", deny_unknown_fields)]`.
   The variant name supplies the [wire tag](#family-wire-format).
   Never add version wrappers, custom Serde implementations, visitors
   or intermediate readers for version selection. Keep one tag list.
4. **Resolve every decoded variant.** Each family implements
   `fn curr(self) -> Current<Self>`. Match the variants exhaustively
   and chain the same conversions. Resolve each child with `.curr()`
   even when the parent is current. Reject malformed storage
   during decoding. Never use a migration loop, error, panic or
   fallback in `curr()`.
5. **Keep frozen encodings explicit.** Never pin a new independent field
   to `FooV1` or the moving `Current<FooVersions>` alias. Use a concrete
   type directly only where a supported codec or signed layout fixes
   its shape. Isolate that codec, document which bytes must survive
   and test it against stored fixtures.
6. **Register the family.** Add its stable ID, current descriptor and
   [history](#auditing-versioned-structs-and-enums) at the first version.
   Exercise real storage reads and writes. Test mixed versions when
   children can advance independently. Verify unaffected values, invalid
   tags, source mismatches and unsupported destinations.

### Family wire format

Store exactly two fields. The string `version` names a family variant.
The `data` field contains its payload. Both `{"version":"V2","data":"Offline"}`
and `{"data":"Offline","version":"V2"}` represent the same V2 mode.

The projection, local key store and keyring event all use this shape
at the root. For example, an empty V2 local key store serializes as
`{"version":"V2","data":{"entries":[]}}`. Original V1 readers cannot
open these tagged V2 roots.

At the storage boundary, enforce these rules.

- Require both fields exactly once, a string tag and no extra fields.
- Let the derived family decoder select the payload type. Reject unknown
  tags and malformed payloads. Never infer a version from field order
  or payload shape.
- Reject retired layouts and intermediate drafts such as `[2,"Offline"]`,
  numeric V2 envelopes, `schema_version: 2` projections and events
  tagged with the string `"2.0.0"`.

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
- Use `ObjectVersion` for `VERSION`, `CURRENT`, descriptors, both
  `Migration` endpoints and all version fields in `MigrationError`.
  Use `.get()` only where the underlying number is required, such as
  a fixed integer codec or a constant comparison.
- Serde encodes `ObjectVersion` itself as a positive integer. Family
  maps carry the matching variant name, such as `"V2"` for version 2.

### Distinguishing storage from protocol fields

- **Local records.** Register the persisted object. For example,
  `SecretSearchCatalog` groups entries in memory. The encrypted
  `SecretSearchCatalogBucket` is the persisted unit.
- **Existing encodings.** Map the original wire tag to the concrete
  type's `ObjectVersion`. V1 search buckets keep their `u8` field.
  The sealed GitHub discovery checkpoint keeps its string tag `"V1"`.
  Registering these families requires no rewrite.
- **Versioned storage keys.** The [local keyring directory](../../../../.cortex/docs/architecture/keyring-vault-architecture.md#local-directory-phase)
  uses `identity_directory_v1` to select `KeyringDirectoryV1`. Preserve
  the original JSON without adding a tag. The directory's format stays
  independent of the protected local key store's envelope version.
- **Pending operations.** The [browser transaction records](../../../../.cortex/docs/architecture/keyring-vault-architecture.md#pending-keyring-operations)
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
  as a migration version. For example, `WrappedDeviceIdentityVersions`
  uses the outer family tag. Inside its V2 payload, the
  [`protection` tag](../../../../nook-auth2/.cortex/docs/spec/cryptography.md#wrapped-device-identity-tags)
  selects the record type and its allowed algorithms.

### Which fields migrate independently?

In the [migration tests](../../../../nook-app-common/src/versioned.rs),
a V1 profile keeps its V1 label while its mode moves from V2 to V4.
The mode family supports V1, V2 and V4. Even if V4 appears first in
the enum, V4 is current and V2 is its immediate predecessor. From V1,
`curr()` reaches V4 with `ModeV4::from(ModeV2::from(value))`.
An explicit migration can stop at V2. A request for V3 fails.

Adding a version tag to a previously untagged field changes the parent
format. Once a parent accepts a tagged child, the child can advance
independently.

- **[Projection](../../../src/vault/vault_format/vault_yaml.rs).**
  `StoredVaultYamlV2` uses `VaultNameVersions` and `VaultStoreIdentityVersions`.
  Its architecture requires `DeviceModeV2`, `VaultTypeV2` and
  `ReplicationTypeV2` in their respective family enums. Each requires
  an explicit mode. An empty string is invalid. The sibling Sentinel
  configuration remains V1. Rows in `secrets`, `joins` and `sentinel_shares`
  carry `RecordTypeDeclarationVersions`. Its V2 `Secret` variant contains
  `SecretTypeVersions`.
- **[Local key store](../../../../nook-auth2/src/auth/local_key_store.rs).**
  Each `LocalKeyStoreV2` entry holds `WrappedDeviceIdentityVersions`.
  Its only supported variant is `V2(WrappedDeviceIdentityV2)`.
- **[Keyring event](../../../../nook-event-log/src/keyring_control/wire.rs).**
  `KeyringEventV2` stores `KeyringProvenanceVersions` directly.
  `KeyringProvenanceV2` stores `CreationRpIdVersions` in recorded evidence.

Keep the current signed representation fixed. For example,
`RecordTypeDeclarationV1` is a scalar in signed metadata, outside the
tagged `RecordTypeDeclarationVersions` family used by projections.
`VaultMetaRecordV2::Secret` requires a declared `SecretTypeV1`.
A join must carry a signing key.

### Reading and saving a local key store

Pass an owned `LocalKeyStore` to [IndexedDB](../../../../nook-wasm/src/storage/keyring/local_key_store.rs).
Validate it and serialize `LocalKeyStoreVersions::from(key_store)`
directly, moving the store without cloning it. Verify the stored text
matches the write exactly. Keep JSON out of the public domain API.

The ordinary IndexedDB reader deserializes tagged JSON directly into
`LocalKeyStoreVersions`. It calls `.curr()` and `.validate()` before use.
[Generation migration](../../../src/vault/vault_generation.rs) checks
directory bindings and copies an admitted V2 store unchanged.

Serde can accept positional arrays and numeric variant indices.
Keep checks for named objects and text tags private to storage.
Never dispatch through dynamic JSON maps or a custom family deserializer.
The physical key `local_identity_keyring_v1` stays unchanged. Require
`"V2"` on the root and on each `data.entries[].wrappedAppKey`. Reject
numeric headers, V1 tags and unsupported protection methods in current
storage. Only the [baseline upgrade](#supported-inputs) accepts a numeric
version 1 source store. The passkey protection record
versions remain 3 and 4. See [migration eligibility](../../../../../.cortex/docs/spec/simple-vault-migration.md#keyring-and-provider-scope).

### Reading a keyring event

The [storage reader](../../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md#reading-a-keyring-event-envelope)
requires tagged V2 events and V2 provenance. A recorded relying party ID
uses `CreationRpIdVersions::V1`. Verify the canonical body signature
and the separate signature on recorded evidence. Reject missing
provenance in a V2 envelope even during migration.

The [baseline upgrade](#supported-inputs) and
[provider reads](../../../../nook-event-log/.cortex/docs/architecture/keyring-control-log.md#reading-a-keyring-event-envelope)
can convert a verified flat v3.6.0 keyring event. Both paths preserve
the original signed body and event ID. Local writes use V2.

### Adding a version to a nested enum

Add a migration only for an explicitly supported transition. The
[mode fixture](../../../../nook-app-common/src/versioned.rs) demonstrates
the rule without keeping obsolete production variants.

1. Keep `ProfileV1.mode` typed as `ModeVersions`. Give `ModeV4` its own
   `Versioned` declaration with `type Family = ModeVersions;` and
   `const VERSION: ObjectVersion = ObjectVersion::new(4);`. Include
   one variant per admitted version.

   ```rust
   #[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
   #[serde(tag = "version", content = "data", deny_unknown_fields)]
   enum ModeVersions {
       V4(ModeV4),
       V1(ModeV1),
       V2(ModeV2),
   }
   ```

2. Implement `From<ModeV2> for ModeV4` beside the existing V1-to-V2
   conversion. For example, `ModeV2::Offline` becomes a V4 payload
   with `Location::Local`. Set `type Current = ModeV4;` in
   `VersionFamily`. Return the matched payload's declared version.
   In `advance()` take one adjacent step, leaving V4 unchanged.
   In `curr()` return V4 directly.

   ```rust
   fn version(&self) -> ObjectVersion {
       match self {
           Self::V1(value) => VersionedObject::version_of(value),
           Self::V2(value) => VersionedObject::version_of(value),
           Self::V4(value) => VersionedObject::version_of(value),
       }
   }

   fn advance(self) -> Self {
       match self {
           Self::V1(value) => Self::V2(value.into()),
           Self::V2(value) => Self::V4(value.into()),
           current @ Self::V4(_) => current,
       }
   }

   fn curr(self) -> Current<Self> {
       match self {
           Self::V1(value) => ModeV4::from(ModeV2::from(value)),
           Self::V2(value) => ModeV4::from(value),
           Self::V4(value) => value,
       }
   }
   ```

3. Target a specific version with the child's own source and destination.

   ```rust
   let mode = ModeVersions::V1(ModeV1);
   let from = mode.version();
   let intermediate = mode.migrate(Migration {
       from,
       to: ModeV2::VERSION,
   })?;
   ```

   `.migrate()` checks the request against the decoded variant. A
   mismatched source returns `SourceMismatch`. Equal versions preserve
   the variant. A higher supported target requires one or more calls
   to `advance()`.
   A downgrade or unknown destination fails with `Unsupported`.
   A step that fails to increase the version returns `TargetMismatch`.

4. Round-trip a V1 profile with a V2 mode and V1 label. Calling the
   parent's `curr()` changes only the mode to V4. For a production
   change, update the registered descriptor and append its history.

### What checks the migration?

- **Compile time.** Exhaustive matches expose missing variants.
  Rust requires `Current` to belong to the family and restricts
  `descriptor()` to that type.
  Rust checks the input and output types of each conversion. The standard
  library supplies `From<T> for T`. Rust does not compare version numbers.
- **Version lookup.** `VersionedObject::version_of` is a `const fn`
  that returns `T::VERSION` directly, without an assertion or comparison
  against `Current`. `VersionFamily::version` returns the matched
  payload's `ObjectVersion`. Both lookups are infallible, as are
  `curr()` and the descriptor getters.
- **Registry.** The [declaration audit](#auditing-versioned-structs-and-enums)
  verifies each `Vn` name against its payload's `ObjectVersion` and
  checks the family's Serde derives and attributes. It rejects
  duplicate numbers and sorts by numeric `VERSION` to check adjacency.
  `Current` must name the highest version. A separate `CURRENT` override
  fails the audit. For distinct registered payloads, the registry
  requires a `From` implementation for each adjacent forward step
  within a family and rejects other declared `From` conversions.
  Multiple variants require an `advance()` override.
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

Current writers require tagged V2 projections on both layouts.
A save or label edit uses the same V2 writer. Reject an unsupported
destination or mismatched `store_id`. A projection rewrite leaves the
signed events and local key store untouched.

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
support the V1 local key store. A V2 store rules out both releases even
on that layout. The release picker checks the observed store version
alongside the layout. See [Simple Vault release compatibility](../../../../../.cortex/docs/spec/simple-vault-migration.md).

Release tags are immutable. A rollback deploys the chosen commit under a
new release tag.

## Reading a release inventory

The checked-in [release-manifest.json](../../../../../../release-manifest.json)
inventories versions for its source tree. Its integer `manifestVersion`
(currently `1`) identifies the JSON envelope. Each entry under `schemas`
pairs the current integer `wireVersion` with the writer's SemVer string
`version`. The format owner defines supported reads and writes.

- **Vault event.** `schemas.vaultEvent` initially pairs wire discriminator
  `3` with contract version `3.0.0`. Only schema `3` is readable.
- **Keyring event.** `schemas.identityEvent` reports the signed body's
  discriminator `1`. The writer contract is `2.0.0` and the enclosing
  event carries the tag `"V2"`.
- **Projection and local key store.** `schemas.vaultProjection` and
  `schemas.localIdentityKeyring` each pair inventory ID `2` with
  contract version `2.0.0`. The stored tag is `"V2"` for both.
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
`V2(KeyringEventV2)` for version `2`. An omitted family,
an extra registration or a duplicate ID fails the check.

The separate coverage check follows types reachable from the
[durable roots](../../../../../../tools/format-registry/src/discovery.rs).
Include the writer schemas, browser layout and independently stored
records such as the local keyring directory, device access profiles,
passkey payloads, encrypted search buckets, GitHub discovery checkpoints
and pending keyring operations. Register each new durable root even when
another format cannot reach it. Wire descriptors reflect Serde structure
or an explicitly frozen encoding.

- The projection, local key store and keyring event V2 descriptors record
  the root tag, content field and variant in `wire.envelope`.
- A family field refers to the child's stable ID and its
  `{version:Vn,data}` encoding, including inside a container.
  The parent descriptor stays fixed as child versions advance.
- Preserve retired V1 descriptors as archive evidence only. The V2-only
  families cover the projection, device mode, vault type, replication
  type, record type declaration, keyring event and provenance, local
  key store and wrapped app key, vault event, vault operation, epoch
  metadata state, vault metadata record and browser generation state.
  Check each compiled payload against its descriptor.
- The registry checks the exact parent and child versions allowed in
  `tools/format-registry/src/discovery/frozen.rs`.
  An exception never carries over to a new parent version. The exact
  parent version owns the descriptor for components without independent
  tags. For example, `PendingKeyringReconciliationV2` owns its progress
  states. Give independently evolving children their own families.
- Keep the published names `identityEvent`, `identityDirectory`,
  `localIdentityKeyring`, `pendingIdentityReconciliation` and
  `localIdentityRecovery`. Discovery checks both Serde read and write
  names before mapping the exact source members to archived Rust names.
  Never rename the archived descriptors to match the source.
- The `identityDirectory` root records the frozen V1 reference from
  `KeyringMember.signing_public_key` to `DeviceSigningPublicKeyV1`.
  Preserve the signing key's existing V1 archive entry and format list.
  This exception applies only to that field of `KeyringDirectoryV1`.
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
  `nook_event_log::event::VaultOperationV2`. At `1.0.0`, the
  archive preserves the original unsuffixed name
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
owning Rust boundary. Browser storage layout, local key store records, projection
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
