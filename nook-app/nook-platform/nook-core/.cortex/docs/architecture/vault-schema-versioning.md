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

- **App semver**
  - **Current value:** Release tag
  - **Owned by:** CI and deployment workflows
- **Simple browser storage generation**
  - **Writer target:** The compiled Simple WASM selects a named format.
    Its lineage lists supported predecessors through that target.
  - **Owned by:** `nook-core` defines the format and transition, and
    `nook-wasm` stages and activates it in IndexedDB.
- **Projection `schema_version`**
  - **Current value:** `1`
  - **Owned by:** `nook-core` `vault_format.rs`
- **Event `schema_version`**
  - **Current value:** `3`
  - **Owned by:** `nook-event-log` `event.rs`

Current builds write event schema `3` and read schemas `2` and `3`. Schema `3`
adds checkpoint replacement fields, so schema-2 readers reject those events
before persistence. Other unsupported versions fail with an actionable error.
These readers verify each signature over the canonical event body under its
recorded schema.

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
- **Minor** adds compatible functionality. A change that requires a user to
  migrate a supported vault before using the release requires at least a
  minor bump. A verified migration that preserves the supported data,
  unlock, and recovery promises can ship as a minor release.
- **Major** breaks a supported promise. Dropping a supported vault reader
  without a supported migration path requires a major bump.

Simple `v3.0.1` and `v3.1.0` both target the original browser vault
format. Their catalog entries both report `["baseline"]`. A populated
baseline vault opens in either release without conversion. The release
picker uses lineage from the shipped WASM and the pinned baseline record
to identify format transitions. See [Simple Vault release compatibility](../../../../../.cortex/docs/spec/simple-vault-migration.md).

Release tags are immutable. A rollback deploys the chosen commit under a
new release tag.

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
