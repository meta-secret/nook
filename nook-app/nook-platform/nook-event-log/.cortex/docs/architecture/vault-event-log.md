# Vault Event Log

## Overview

**Status:** Implemented (see [#112](https://github.com/meta-secret/nook/issues/112), PR #118+, PR #181)
**Supersedes:** scalar `vault_version` whole-blob sync in [unified-vault.md](../../../../.cortex/docs/architecture/unified-vault.md)\
**Migration coordination:** [#52](https://github.com/meta-secret/nook/issues/52) — safe projection import via `vault-imported` genesis event (not YAML schema v2 cutover)

## Decision

Replace mutable projection replication with an **immutable, content-addressed event log** synchronized by **set union** across providers. Rebuild the encrypted materialized vault with a **causal DAG** and a **deterministic Nook-specific reducer**.

Nook validates the signed graph, authorizes edits and applies the rules
for secrets and security epochs. Automerge tracks cloud event IDs and
concurrent secret versions in separate documents. A scalar revision,
wall clock or hash ordering cannot choose a winning secret or security
state.

### Keyring-owned DEKs

The vault event log encrypts secrets under a DEK.
That DEK is generated and held by a **keyring**.
The vault cannot exist without an authorizing keyring.
Member and app-key roster changes are written to the
[keyring control log](keyring-control-log.md), the membership authority.
The vault log keeps the causal actor record its replicas validate offline:

- An app key approved by the keyring holds the vault DEK from its keyring
  envelope. On first open it appends a self-signed `join-approved` under the
  Simple self-enrolment policy below.
- An app key revoked from the keyring is revoked from each vault with
  `device-revoked` and a key-epoch rotation before that vault's next write.
- The vault's `auth:` envelopes remain readable vault metadata.

See [keyring-vault-architecture.md](../../../../.cortex/docs/architecture/keyring-vault-architecture.md#join-an-installation-to-a-keyring).

## Architecture

```text
local command
  → signed encrypted event (canonical JSON + Ed25519)
  → IndexedDB event store
  ↔ set union ↔ GitHub / Drive / iCloud / S3 / local folder
  → validate hash, signature, schema, parents
  → causal DAG
  → deterministic encrypted projection
  → encrypted WASM session + page-scoped plaintext (unlocked only)
```

### Source of truth

The immutable event set is authoritative. These are **derived caches only**:

- encrypted IndexedDB projection;
- optional immutable checkpoints;
- ciphertext-backed unlocked WASM session;
- page-scoped plaintext UI arrays.

Projection YAML is a browser-local import/export format, not a provider sync
artifact for event-log vaults.

## Event identity

- **Event ID**
  - **Rule:** SHA-256 of canonical body bytes (`sha256u:{base64url_no_pad}`)
- **Provider addresses**
  - GitHub and local folders use
    `meta-secret-nook/{identity_id}/{store_id}/events/{digest}.yaml`.
    S3 prepends the mount’s optional key prefix to this path.
  - Drive uses `{digest}.yaml` in the resolved event folder and checks
    `appProperties.event_id` against the name.
  - CloudKit combines the log namespace and event digest in its record name.
    See [Shared provider targets](#shared-provider-targets) for placement.
- **Writes**
  - **Rule:** append-only; `put_event_if_absent`
- **Duplicate identical event**
  - **Rule:** success (idempotent)
- **Same path, different bytes**
  - **Rule:** quarantine (corruption)

Current event schema `3` binds each event to `actor_signing_public_key`. The
actor id must be the SHA-256 digest of that Ed25519 public key. The event
signature must verify over the canonical body before a current-schema remote
event enters the local event set.

Vault passphrases are gone from the log. The `password-added`,
`password-rotated`, and `password-removed` operations and the
`password_entries` of checkpoints, genesis imports, and the YAML projection
have no migration path. Events that carry them fail to parse. The keyring recovery passphrase in
the [keyring control log](keyring-control-log.md) is the only passphrase
backup.

Checkpoint and visibility rules:

- An `epoch-checkpoint` persists `secrets`, `members_checkpoint_hash`, and the
  complete rewrapped `rotated_meta_records` set.
- It also carries `vault_name`, the vault name re-encrypted under the new
  `secrets_key`. A checkpoint without it leaves the vault unnamed in the new
  epoch, because a name under the retired key is unreadable after rotation.
- A schema `3` checkpoint is the event's sole operation. It has exactly one
  direct parent, that parent is a single security trigger, and its `key_epoch`
  equals the trigger event id. Invalid standalone or bundled checkpoints are
  quarantined.
- Projection replaces the prior sets. Explicit empty arrays clear them.
- Accept signed schema `3` only. `VaultEventV2`, `VaultOperationV2`
  and `EpochMetadataStateV2` keep that wire format. A missing
  `rotated_meta_records` array invalidates the checkpoint. Never
  retain previous metadata by omission.
- Remote security triggers remain hidden until their authorized checkpoint is
  visible. Every causal descendant of a hidden trigger is hidden with it.
- When rejected events contract the accepted graph, metadata is rebuilt from an
  empty state so removed grants cannot survive in session caches.

Non-genesis events are also checked against the event's causal past. An actor is
accepted only if it is:

- the import root;
- introduced by a causally prior `join-approved` /
  `sentinel-participant-enrolled`; or
- publishing its own self-signed membership event under a narrow policy:

- **`join-requested`**
  - **Self-signed rule:** Always allowed when self-signed (pending join)
- **`join-approved`**
  - **Self-signed rule:** Conditional
    - Self-signing is only for Simple-vault self-enrolment by a vault key holder.
    - Causal ancestry must have no Sentinel membership or share operations.
    - Those operations are `sentinel-participant-enrolled` and `sentinel-shares-issued`.
- **`sentinel-participant-enrolled`**
  - **Self-signed rule:** Never self-signed; must be signed by an already-authorized actor (owner approval / genesis)

The current event body requires the signing-key field. The shared signing-key
type explicitly distinguishes `Unavailable` from a validated Ed25519 hex key.
Current signed events reject `Unavailable`. Missing fields are not backfilled or
accepted through a compatibility shape.

Every encrypted secret payload also requires two non-empty vault-keyed tags:

- `identity_fingerprint` identifies the logical item while excluding its
  password/secret value and provider metadata;
- `fingerprint` identifies one complete secret version, including the
  password/secret value and bound to the logical identity.

They cannot be collapsed. Matching identity with a different version is how
import reconciliation preserves a changed password as a separate item instead
of silently overwriting it.

### Sentinel genesis correction

The target Sentinel lifecycle does not build a vault roster incrementally through
pre-genesis events. Participant public keys are collected in a separate typed
genesis session before a `store_id`, vault event set, or authorized actor graph
exists. Atomic Sentinel genesis creates the initial authorized roster, policy, and
complete encrypted share commitments together. The current
`sentinel-participant-enrolled` / `sentinel-shares-issued` sequence is implementation
debt and must not be treated as the target protocol. See
[sentinel-genesis.md](../../../../.cortex/docs/architecture/sentinel-genesis.md).

## Canonical encoding

Events are hashed and signed over **canonical JSON**:

- object keys sorted lexicographically at every level;
- array order preserved (`parents` sorted before signing);
- `created_at` contributes to the digest, but the reducer never compares
  timestamps to choose between edits.

SHA-256 and Ed25519 operate on the same canonical body bytes. The body
includes the schema, vault `store_id`, actor ID and public key, parent
hashes, timestamp, key epoch and operations. Changing a parent changes
the event ID and invalidates the original signature. The signature does
not bind a provider, folder or keyring placement. Readers check the
target and namespace separately, then verify the digest, vault,
signature and actor authorization.

Implementation: `nook-app/nook-platform/nook-event-log/src/canonical.rs`.

## Causal model

The writer records the heads it observed in `parents`. These signed
parent hashes and their transitive ancestors form the event’s causal
context. A signature binds that claim about history. It cannot prove
the writer saw every event.

- **before:** ancestor in the DAG;
- **concurrent:** neither event is an ancestor of the other;
- **join:** a later event references both heads.

Unknown-parent events stay **pending** until dependencies arrive.

Provider-neutral parent indexing, heads, ancestry, concurrency, pending events,
and topological order live in
`nook-app/nook-platform/nook-replication/src/causal_graph.rs`. Vault event-envelope validation
and actor authorization live in `nook-app/nook-platform/nook-event-log/src/graph.rs`.

### Merge guarantees

For an accepted vault history, the immutable signed events form a
state-based conflict-free replicated data type (CRDT) called a
grow-only set (G-Set). Each replica holds events keyed by content hash.
Replicas merge by set union, even when they transfer only missing events.
`LocalEventStore::union_remote` verifies each incoming envelope,
including duplicates, before joining immutable IDs with ordinary Rust
collections. A repeated ID keeps its local bytes.
The graph still determines authorization, pending ancestry and quarantine.

- **Associative** — grouping a batch differently gives the same result.
- **Commutative** — exchanging the two inputs gives the same result.
- **Idempotent** — receiving the same event again adds nothing.

Replicas converge when they receive the same valid events and apply the
same schema and reducer rules. Readers can disagree while one sees only
part of the history or uses older conflict rules. The merge laws apply
to the event set. The reducer determines which secrets are live and
which conflicts require a decision. A tombstone changes that projection
without removing the signed event it references.

### Concurrent writers

In this example, `A` creates the vault, `B` approves the second device
and `C` creates a secret. Each device adds an independent secret and
then replaces the secret from `C` without seeing the other branch.

- The laptop sees `A → B → C → D → Fa`. Event `D` adds a secret and `Fa`
  replaces the version created by `C`.
- The phone sees `A → B → C → E → Fb`. Event `E` adds another secret and
  `Fb` replaces the same version independently.
- After exchange, both retain all seven events. The heads are `Fa` and
  `Fb`. If `Fb` arrives before `E`, it stays pending until its ancestry
  is available. The additions from `D` and `E` both survive. The two
  replacements of `C` form a conflict.

Signed parent links establish causality even when the clocks disagree.
Timestamps contribute to event identity, but a later timestamp cannot
make one branch a descendant of another. Event IDs break ties in
deterministic traversal. Joining the heads alone does not choose a
winning secret. Offline writes require an unlocked vault and remain
subject to membership and key-epoch checks. No quorum certifies a write.
A local choice has no global finality while other branches can arrive.

Writers publish separate immutable event objects. On S3, each device
updates its own [publisher manifest](#s3-publisher-manifests). The
manifest tells readers where to look. It cannot establish that a
provider has disclosed every branch. An event hidden permanently cannot
contribute to convergence.

## Domain projection

The reducer (`nook-app/nook-platform/nook-event-log/src/projection.rs`) must yield the same
result for every permutation of the same valid event set.

- **`secret-created`**
  - **Semantics:** Grow-only; idempotent duplicate
- **`secret-deleted`**
  - **Semantics:** A delete tombstones the version it observed. A concurrent
    replacement has a different ID and survives deletion of the old version.
- **`secret-replaced`**
  - **Semantics:** Atomic tombstone + new record
- **Concurrent replacements**
  - **Semantics:** Both new records live; conflict group on old id
- **`secret-conflict-resolved`**
  - **Semantics:** An explicit choice can reject only observed candidates
    in the same conflict. See [Resolving a partial view](#resolving-a-partial-view).
- **Independent concurrent adds**
  - **Semantics:** Both preserved
- **Concurrent creates with the same login identity (same website+username, different secret ids / passwords)**
  - **Semantics:** Both preserved as separate live secrets — **no password merge, no LWW**; neither password may be dropped. Sync is not import enrich/dedup.
- **`vault-named`**
  - **Semantics:** The vault display name, encrypted under the epoch's `secrets_key`. The last name in topological order wins, so concurrent renames settle on one name on every device. Joined devices learn the name from it.
- **`device-revoked`**
  - **Semantics:** Starts new **key epoch** with fresh vault keys and checkpoint
- **Concurrent security epochs**
  - **Semantics:** Security conflict — fail closed; local edits are blocked until all devices sync/recover

File-sync disconnect/reconnect coverage (shared vault bucket cleared, offline concurrent
`login-a-1` creates, reconnect):
`nook-app/nook-platform/nook-core/tests/event_log_file_sync_replication.rs`.

### Resolving a partial view

When replacements fork, the reducer builds one temporary Automerge
0.12.0 document per connected secret lineage. It derives an opaque token
from the signed event ID, secret ID and an ordinal for repeated writes.
The token identifies the Automerge actor and the value assigned to
`version`. Secret payloads stay outside Automerge. Nook rebuilds this
state from signed events without storing or transmitting the document.

The reducer in `nook-event-log/src/projection/replacements/register.rs`
uses the signed ancestry to select the Automerge changes for each step.

- **Edit.** `transaction_at` starts from the observed changes to the
  version the edit replaces. An unseen branch remains concurrent.
- **Choice.** `get_all_at` checks that the chosen version was still
  available in the signer’s view. Only the observed versions named in
  the choice within that fork supply the transaction’s dependencies.
- **Result.** `get_all` returns all surviving assignments. Nook maps
  them back to secret IDs and excludes deleted or retired versions.
  Membership and security epochs keep their own authorization checks.

#### What a resolution can reject

A resolution records a choice among observed versions. A version counts
as observed when its creation event is an ancestor of the resolution
through signed parent links. Merely storing its bytes locally is
insufficient. Consider the competing replacements of `C` above.

- **Successive edits.** If a device replaces the version from `Fa` again,
  the new version competes with the version from `Fb`. The superseded
  version stays tombstoned.
- **Unseen edit.** A choice between `Fa` and `Fb` cannot reject a third
  concurrent replacement `Fc` that the signer has never seen. If the
  signer chose `Fa`, the remaining conflict is between `Fa` and `Fc`.
- **Unseen successor.** If the phone edits `Fb` to `Fb2` while the laptop
  rejects `Fb`, the laptop’s choice cannot reject `Fb2`. The conflict
  now offers `Fa` and `Fb2`.
- **Nested conflict.** Suppose two writers replace `Fa` concurrently.
  A choice between those edits can resolve the fork at `Fa`. To resolve
  the fork at `C`, the decision must have observed competing direct
  replacements of `C`. Discovering `Fb` later cannot supply that context
  retroactively.
- **Concurrent choices.** Independent choices of the same version agree.
  Opposite choices leave both versions as candidates. A later resolution
  can settle the conflict after observing both decisions.
- **Explicit deletion.** Deleting one candidate cannot by itself approve
  the other. The surviving version still needs confirmation. A resolution
  cannot restore a deleted version.

#### Version identity across edits and rotation

The reducer identifies each candidate by its creating event ID and
secret ID. One event can advance several branches. Reimporting an
identical version preserves any tombstone. Reusing an existing secret
ID with a different payload, fingerprint or origin fails projection.

An authorized epoch checkpoint replaces the encrypted snapshot. It
preserves the lineage of replacement versions it carries forward under
the new key. The reducer discards omitted ciphertext and rejects reuse
of the retired secret IDs. Rotation cannot confirm a surviving branch
on the user’s behalf. Clearing the vault resets the replacement history.

#### Reviewing a choice

A choice in the web dialog belongs to the displayed conflict and
unlocked session. The browser discards a queued choice when the session
or dialog changes. If Rust rejects a stale choice, the browser refreshes
the candidates for review without replaying the click.

The `partial_visibility` fixture in `nook-event-log/src/projection.rs`
checks all 24 delivery orders of the four events after `C`, with the
phone clock behind, matching or ahead of the laptop clock. The cases
in `nook-event-log/src/projection/replacements.rs` cover later edits
and conflicting decisions.

## Key epochs

Device revocation rotates
`secrets_key` / `members_key` so append-only history cannot resurrect access.
Epoch identity is the rotation **event id**, not a global integer.

The implemented epoch path creates fresh vault keys, re-encrypts live secrets,
rewraps auth/member metadata for remaining authorized entries, and appends an
immutable `epoch-checkpoint`. Concurrent security rotations are detected in the
projection, surfaced through WASM/UI, and fail closed for further local edits.
Revocation metadata remains staged until the trigger/checkpoint pair commits.
A failure before that atomic commit restores the live session metadata. A
failure after commit resets the complete live vault session. Reconnect resumes
the durable security-epoch recovery plan before ordinary edits are allowed.

## Provider interface (target)

```text
list_event_ids(provider, store_id, cursor?)
fetch_event(provider, store_id, event_id)
put_event_if_absent(provider, store_id, event_id, bytes)
```

No `update_event` or `delete_event` in v1.

The active provider adapters are GitHub, Google Drive, iCloud, and
S3-compatible storage.

### Shared provider targets

Google Drive and iCloud providers always sync under one shared target. The
provider-settings wire version is independent of the vault event schema.

- **Google Drive:** Events live below the account's one `meta-secret-nook`
  root folder, named by the provider's `folderId` (connect reference
  `shared:{folderId}`).
  A Drive reference without a folder fails closed; no hidden app-data root
  exists.
- **iCloud:** Event records are children of the CloudKit share root named by
  the provider's `icloud-share-v1:` target. The owner queries its private
  database and each participant queries its shared database.

Every target keeps one namespace per keyring log and per vault, each vault
in the folder of the keyring that filed it:

- **Path-addressed targets:** each vault is its own
  `meta-secret-nook/{identity_id}/{store_id}/` subdirectory. An S3 location
  holds the same paths as object keys.
- **Google Drive:** each vault is its own `{store_id}` subfolder of its
  keyring's folder in the root.
- **iCloud:** each record's queryable `location` names its namespace,
  `vault:{store_id}:{identity_id}`.

The events of different vaults never share a namespace. Several vaults, of
one keyring or of different keyrings, therefore coexist in one target.
[Keyring control log](keyring-control-log.md#store-the-log-once-per-provider-mount)
owns the keyring namespace.

No event files are automatically moved, renamed, or deleted. The event
classification guard still runs inside each namespace: a different
`store_id`, multiple store IDs, unreadable files, or invalid event bytes fail
closed before any writes.

### S3 objects and create-only writes

Requests use path-style addresses, `{endpoint}/{bucket}/{key}`. Each
namespace sits below the optional mount prefix.

- A vault uses `[prefix/]meta-secret-nook/{identity_id}/{store_id}/`.
- A keyring log uses `[prefix/]meta-secret-nook/{identity_id}/log/`.

Each namespace holds three kinds of object.

- `events/{digest}.yaml` stores the immutable signed event.
- `segments/{digest}.json` stores one immutable publication record. Its
  digest is SHA-256 of the exact segment bytes, encoded in hexadecimal.
- `manifests/{publisher}.json` points to the newest segment for one
  publishing device. This is the only object that publisher replaces.

An event write uses a create-only `PUT` with `If-None-Match: *`. The adapter
does not retry it.

1. A `2xx` answer means the event is created.
2. A `412` answer means the key is taken. Read the object back and settle it as
   the local-folder adapter settles an existing event file.
   - The same bytes mean the event is already stored. The write succeeds.
   - Different bytes are corruption. The write fails and names the event.
   - A missing object is an unresolved conflict. The write fails.
3. A `403` answer is the typed key refusal that
   [the S3 provider](../../../../.cortex/docs/architecture/auth-providers.md#s3-compatible-storage)
   describes.
4. Any other answer fails with its category and status only.

**Prohibited:** overwrite a taken key with the new bytes, or send the `PUT`
again until the key looks free.

**Required:** read the object back and compare. The key names the event by its
digest, so the same bytes are a success and any other bytes are corruption.

### S3 vault placement

Each vault has one claim at
`[prefix/]meta-secret-nook/placements/{store_id}.json`. This `V1`
object names the vault in `store` and its owning keyring in `identity`.
Each regular vault discovery reads that exact key before listing
publisher manifests, even with a warm cache. It skips the namespace
listing. An admitted write in the same operation can reuse that
placement once. A later operation must check it again.
Keyring logs already have an unambiguous path and need no claim.

To establish a new vault’s placement, create its claim with
`If-None-Match: *`. If the key already exists, verify its contents.
Two keyrings racing to publish the same vault cannot both claim it.
The claim locates the log. It grants no access and commits no events.

### S3 publisher manifests

The publisher is the device uploading a batch. It may relay signed events
from other authors. The placement is the SHA-256 digest of
`PlacedNamespace::root()`, the path ending in `/events` without the
mount prefix. The publisher ID is SHA-256 of the hexadecimal placement
digest followed by the device ID. Each device has a separate pointer
in each log.

Both pointers and segments must match the compact JSON bytes defined in
`nook-core/src/sync/s3_protocol/heads/wire.rs`. Readers reject reordered
fields, extra whitespace and trailing newlines. The field order is fixed.

- **Pointer.** `version` (`"V2"`), `placement`, `publisher`, `tip`, `head`.
  The tip names the latest segment by digest. The pointer stays bounded
  as the publisher adds events.
- **Segment.** `version` (`"V2"`), `placement`, `publisher`, `event`,
  `previous`, `change`. The first link is `"First"`. Each later link is
  an object whose sole field `Prior` contains `digest` then `head`.
- **Head.** `hash` (64 lowercase hexadecimal characters), then
  `sequence` (an integer from 1 to 1,000,000). This sequence orders one
  publisher’s inventory changes. Only signed event parents establish
  causality between vault edits.

#### Merging the discovery inventory

Each log has one Automerge inventory. Every publisher adds event IDs
to the root map. If a laptop and a phone independently publish different
events, both keys survive the merge. If they relay the same event, the
map still names one ID. A secret deletion publishes another event and
leaves the earlier IDs in the inventory.

The protocol admits one deterministic Automerge change per segment.

- Hash the ASCII bytes of `nook:manifest:automerge:v1:` followed by
  the placement and publisher digests in lowercase hexadecimal, with no
  separators between them. Use the 32 raw SHA-256 bytes as the actor.
- Start the sequence and operation number at one. Increment both once
  per segment. The first change has no dependencies. Each subsequent
  change depends only on the preceding change from that publisher.
- Put the Boolean `true` under the full `EventId::as_str()` key at the
  root, with no predecessors. Set the timestamp to zero. Omit the
  author, message and extra bytes.

The S3 segments carry these changes across devices. The reader
materializes the document in memory. The separate
[secret conflict projection](#resolving-a-partial-view) uses signed
vault ancestry and never sends its Automerge changes to S3.

#### Discovering committed events

1. List the log’s `manifests/` prefix with `ListObjectsV2`. Read every
   page before treating the result as a complete publisher listing.
2. Read each changed pointer with `If-Match` using the quoted ETag from
   the listing. Follow segment links backward to a known tip or the start
   of the chain. Check each segment’s canonical serialization, digest,
   placement and publisher.
3. Rebuild each change locally from the placement, publisher, event ID
   and predecessor. Compare its standard Base64 encoding and resulting
   head with the advertised values. Never pass provider-supplied change
   bytes directly to Automerge.
4. Apply verified changes oldest first along each publisher’s chain.
   Publishers can interleave. An exact replay has no effect. Reject a
   missing dependency or any difference between the document’s heads
   and the set of publisher heads.
5. Read the event IDs from the document’s root keys. Retrieve missing
   bodies by their exact keys. Verify the signed history, membership
   and epoch rules before admitting the inventory.

The reader accepts at most 4,096 publishers across 128 listing pages
of up to 1 MiB each. A claim, manifest or segment can occupy at most
4 KiB. A namespace can contain at most 1,000,000 published segments
across its publisher chains.
Duplicate publishers, repeated continuation tokens and incomplete
listings fail the read. Each chain must reach its previously observed
tip, if any. Cycles and repeated event IDs within one chain fail the read.

#### Cost and compatibility

- **Cold read.** Rebuild the document from the published history. A
  restart can reuse [verified local segments](#reusing-s3-segments-after-restart)
  after checking the live pointers.
- **Warm read.** List publishers. Unchanged heads allow reuse of the
  document and its event IDs. For changed publishers, fetch only the
  suffix since each known tip. Applying it locally still copies the
  document and reads all root keys. Regular sync never lists the
  `events/` or `segments/` prefixes.
- **Interoperability.** All readers and writers must agree on the V2
  manifest and segment format. The separate placement claim stays at
  V1. There is no fallback for older pointers or loose event files.
  An object unreachable from any manifest is unpublished.

`ManifestChange::build` in `nook-event-log/src/manifest.rs` defines the
canonical bytes. Clients must reproduce the exact raw Automerge change
and its hash. A semantically equivalent assignment with a different
encoding fails verification. Clients exchange immutable segments and
conditional pointers over S3 without an Automerge sync session.

#### Publishing a batch

1. Write or verify the immutable event bodies. Keep the corresponding
   outbox entries pending.
2. Extend this publisher’s chain with immutable segments. Use
   `If-None-Match: *` on new objects and verify existing bytes before
   reusing an object.
3. Apply the proposed changes to an isolated document. Its keys must
   equal the union of the admitted IDs and the batch. A lost race
   leaves the admitted document untouched.
4. Create the first manifest with `If-None-Match: *` or update
   it with `If-Match` and its observed ETag. The successful conditional
   write commits the batch. Acknowledge delivery only after confirmation.

Different devices advance independent pointers. Two sessions on one
device can read the same tip. If one wins the conditional write, the
other must read the winning tip before appending missing events.
An event outside the approved history and pending batch could revoke
access. The vault manager handles a manifest conflict by refreshing
the history once and rechecking authorization before it tries again.
Missing approved events stop publication.

The adapter allows three attempts. A changed pointer read (`404`, `409`
or `412`), a segment create conflict (`409`) or a conditional pointer
write conflict (`409` or `412`) triggers a fresh listing within that
budget. Exhaustion leaves delivery pending.

#### Interruptions and trust

- **Before commit.** A crash can leave unreferenced bodies or segments.
  Readers ignore them. The next unlocked vault sync can publish missing
  events from durable local history, even without an outbox entry,
  and verify any objects already present.
- **Lost response.** The pointer may already have advanced. A fresh read
  determines which events are committed. A retry can verify existing
  bodies and skip events already on this publisher’s chain. If all are
  present, the pointer needs no further write.
- **Untrusted storage.** The manifest and segments are discovery metadata.
  Even a valid digest cannot grant membership, resolve a conflict or
  establish freshness. A provider can withhold a publisher’s history.

#### Deleting a vault everywhere

Only administrative deletion lists the `events/` and `segments/` prefixes.
It inventories the vault’s event, manifest and segment keys before
deleting anything. This includes unpublished objects left by interrupted
writes.

1. Delete the listed manifests with `If-Match` so a changed pointer
   stops deletion. Check the manifest listing again before continuing.
2. Delete the listed segments, then the listed event objects. Check
   again that no publisher manifest remains.
3. List the exact placement claim key to obtain its ETag. If present,
   verify the store and owner with a conditional read and delete the
   claim with the same `If-Match` value.
4. Clear the local [observed tips](#reusing-s3-segments-after-restart)
   only if they still match the snapshot taken before deletion.

The first error stops the operation. Deletion spans multiple requests.
It cannot undo earlier deletes or prevent a concurrent writer from
creating new objects after the listing.

### Provider vault listing

A target keeps keyrings, and each keyring's mount replicates every vault it
owns, as
[recover a keyring from a sync provider](../../../../.cortex/docs/architecture/keyring-vault-architecture.md#recover-a-keyring-from-a-sync-provider)
states. Setup and keyring recovery read the vault namespaces a target holds
before anything is written, to describe each keyring; the user decides per
keyring, never per vault.
Rust builds each `ProviderVaultSummary` from transport metadata.
The listing skips event downloads for vaults a local keyring holds.
Nothing is decrypted. The browser shows the name from its local vault
registry when available. Otherwise it shows the vault’s short ID.

- **Short id:** the first eight characters of the store token.
- **Keyring:** the keyring whose folder files the vault, by its label when
  a keyring on this browser is it, otherwise by its short id.
- **Event count:** the number of distinct discovered event IDs. Duplicate
  Drive files and multiple S3 publishers of one event count once.
- **Created:** the earliest reported time of the namespace or its events.
- **Last activity:** the latest reported event time, or the namespace time
  when it holds no events.

Transports report what their listings carry cheaply:

- **Google Drive:** the `createdTime` of each namespace folder and event
  file. A malformed timestamp fails the listing closed.
- **GitHub, iCloud, local folder, S3:** the event count and short id only.
  Their times stay `Unreported` and the UI omits them.
  S3 skips folders with no published events and verifies each listed
  vault’s placement. Counting event IDs checks prior observations
  without advancing them.

For Google Drive, Rust verifies each signed keyring control log even
when the listing needs no vault events.

- **No local app key selected.** Rust lists vaults from metadata alone.
  It checks the listed event IDs against the
  [previously admitted IDs](#checking-native-cloud-history-after-restart)
  without advancing that record. Metadata cannot establish a grant
  for an app key.
- **Local app key selected.** Rust reads the full signed log of each
  vault that no local keyring holds. It uses the exact namespace from
  the initial listing without listing the folders again. Each such
  vault ID must have exactly one result for this app (granted,
  requested or neither). Only a confirmed absence of both a grant
  and a request marks the vault as locked. A missing result fails
  the listing.

If Rust cannot verify a required event, the listing fails.
A namespace duplicated by hand fails the listing closed, as sync does. How
setup groups listed vaults under their keyrings and decides per keyring is
owned by
[auth-providers.md](../../../../.cortex/docs/architecture/auth-providers.md#what-the-provider-already-holds).

### Provider synchronization

Apply these rules during provider sync:

- During outbox flush, upload queued events that are absent remotely. Then
  repair the provider with any missing local event-store events.
- During pull, validate fetched remote event hashes and signatures. Stop
  before import if a signed body belongs to another `store_id`.
- Publish epoch checkpoints before triggers for every provider, including local
  folders. Quarantine incomplete pairs and descendants.
- Treat old-frontier concurrency as a blocking conflict. Commit import unions
  in one IndexedDB transaction.
- Reject signed events outside schema `3` before persistence.
- Let Simple vaults adopt authorized keys before replay. Clear missing
  authorization. Require a new Sentinel ceremony.
- Use a complete trigger/checkpoint pair for each security rotation.
- Classify the provider event set before writing outbox or repair events.

- **Empty**
  - **Action:** May be initialized from the active local vault
- **Exactly the active `store_id`**
  - **Action:** May be union-synced
- **Different `store_id`**
  - **Action:** Fail closed before any write
- **Multiple discovered `store_id`s**
  - **Action:** Fail closed before any write
- **Unreadable event files**
  - **Action:** Fail closed before any write
- **Invalid event bytes**
  - **Action:** Fail closed before any write

Another vault's events in the vault's folder stop sync with an observable
error. Nothing is imported or repaired, and the current local vault must not
silently take over provider data.

Event-log provider sync never writes the materialized projection. Normal
provider fan-out appends YAML event files. It repairs missing provider events
from the local event store.

Drive event storage tolerates duplicate event files for the same event name.
Fetch:

- downloads all matches;
- skips unreadable or wrong-id candidates;
- accepts only bytes whose content-derived event id matches the requested id;
- treats identical duplicates as one event; and
- reports divergent valid envelopes as corruption.

If Drive returns files by name but none matches the event ID, a
required read fails. It reports an ID mismatch if any copy yields a
different ID. Otherwise it reports malformed data.

The create-only write (`put-if-absent`) treats those invalid copies
as absent so it can publish valid local bytes. A listed name alone cannot
confirm delivery during outbox flush.

Drive list only counts files whose `appProperties.event_id` matches the filename
digest. Name-only junk cannot inflate assess/sync downloads. Provider sync
fetches only remote event ids that are missing locally.

### Incremental event discovery

The Rust manager in WASM uses an Automerge map to track the event IDs
discovered for each cloud log. Drive, iCloud and GitHub supply native
listings and changes. S3 publishes
[Automerge changes in immutable segments](#merging-the-discovery-inventory).
The inventory tells the manager which signed events to fetch.
It cannot grant access or select a winning secret.

Each mount tracks the keyring control log separately from the vault
log. Switching mounts preserves their in-memory inventories. Locking
or resetting the manager clears those inventories. After unlock, an
[encrypted checkpoint](#resuming-native-cloud-discovery) can supply
a starting point for a fresh provider request. The manager still
checks [previously admitted IDs](#checking-native-cloud-history-after-restart)
to detect missing history.

#### Native cloud inventories

Drive, iCloud and GitHub keep their existing remote formats. Rust
reconstructs Automerge additions in memory. It never uploads these
changes to the native providers.

- **Identity.** Hash the event ID string with SHA-256 to derive a
  publisher. The [same change builder](#merging-the-discovery-inventory)
  used by S3 binds that publisher to the placement. Each event starts
  at sequence one with no dependencies. Arrival order does not matter.
- **Limits.** The first two hexadecimal digits of the publisher select
  one of 256 documents. Each allows up to 8,192 actors. A log allows
  up to 1,000,000 IDs in total. Exceeding either limit fails discovery.
- **Cost.** The manager caches membership from the root keys. It adds
  only unseen IDs, reads the keys of changed documents and reuses
  unchanged documents. It still checks that the resulting ID set
  matches the complete provider inventory.

For example, a Drive listing that adds two files for one event contributes
one key. Deleting one file leaves the key visible. If a later complete
listing omits the last copy of an admitted event, the manager reports
missing history. A provider deletion cannot authorize removal of a
signed event from the vault.

#### Google Drive

Cold discovery takes a start token before listing the resolved Drive
folder, then drains changes through the final start token. It tracks
each file ID separately,
so removing one duplicate leaves the others. Subsequent pulls and saves
consume additions, moves, trash and removals from the changes feed.
An ambiguous folder change requires a fresh folder listing.

Before creating an event, Drive checks all pages of exact-name matches
and verifies the bytes. It reads back a new upload by its returned file
ID. Drive has no atomic comparison across the whole folder. The writer
checks the feed before publishing and after each write. An unexpected
change stops acknowledgement and requires fresh validation.

#### iCloud

CloudKit reads zone changes in the owner’s private database or a
participant’s shared database. For a custom zone it tracks records by
name, groups them by location and applies deletions. The same scan
resolves placement and event IDs. Ambiguous placement fails discovery.
Before publishing, CloudKit refreshes the inventory through the final
page. In a custom zone the inventory and sync token advance together.
A `changes/zone` failure stops the operation except for
[explicit expiry of a restored token](#interruption-and-failure).
Only `_defaultZone` uses `records/query` for discovery.

The writer verifies any records already present in a retried batch
before creating missing records. It then refreshes the inventory and
checks that the placement still matches and the inventory contains
exactly the approved IDs and the batch. The write response alone
cannot advance the cursor.

#### GitHub

GitHub reads the default branch tip and its root tree over an
authenticated connection. Cold discovery reads the recursive tree at
that exact SHA. A matching tree allows reuse of the inventory. For a
changed tip, compare the previous and current commits by SHA. If the
comparison shows a non-additive change, diverging history, at least
300 changed files or more than 250 commits, read the current pinned
tree again. An inconsistent comparison, an access failure, a truncated
tree or ambiguous placement fails discovery.

For an existing branch, the writer verifies any replayed bytes against
the listed blob SHA. The GraphQL mutation `createCommitOnBranch` adds
missing event paths only when `expectedHeadOid` matches. A competing
commit invalidates that expectation. For a large upload, each batch
uses the previous commit’s result as its expected parent. An interruption
can leave earlier batches committed. An empty repository needs an initial
create through the Contents API. No write force-updates a branch.

#### Admission and publication

No partial page sequence establishes a new baseline. Local folders
still use a full listing.

Discovery only identifies candidate events. The manager checks current
access and fetches missing bodies for validation under the signed graph
and epoch rules above. A remote deletion does not remove local history.

- **Save.** Refresh the inventory and validate new events, including
  revocations, before writing. Check the current epoch, device access
  and signing key. A previously admitted event disappearing stops the
  write.
- **Pull.** Read-only callers stop after admission. An authorized sync
  of an unlocked vault can also publish local events absent from the
  provider, even after the original tab closes.
- **Keyring.** Before publishing keyring events, reload the local
  keyring log and recheck revocations and the member’s encryption
  and signing keys. Another tab may have revoked the writer during
  the pull.
- **Race.** A vault or keyring inventory conflict triggers one fresh
  discovery and authorization check. A second failure leaves delivery
  pending. The next sync can retry with durable local event bytes.

### Unchanged vault pulls

The manager reads the event index, indexed bodies, projection heads and
key epoch in one read-only IndexedDB transaction. A missing body counts
as missing locally even when its ID is indexed. A matching remote ID set
alone cannot justify reusing the session projection.

The manager skips the local union and projection rebuild only if all of
these checks pass against the last validated projection:

- The unlocked session belongs to the same vault and device.
- The remote IDs match the available local IDs. The index and SHA-256
  digests of the stored event bytes still match the validated set.
- The in-memory and persisted heads and key epoch agree with the checkpoint.
- The current session projection and the stored vault snapshot match the
  last synchronized content.

This still reads and hashes local history. An unchanged pull saves the
cost of rebuilding the graph, projecting events and rewriting local state.

## IndexedDB storage

`nook_db` version `2` separates event-log state into dedicated object stores:

- **`events`**
  - **Purpose:** Immutable event bytes and event indexes
- **`outbox`**
  - **Purpose:** Durable per-provider retry queue
- **`projections`**
  - **Purpose:** Projection heads and key-epoch markers
- **`provider_receipts`**
  - **Purpose:** Admitted cloud event IDs, encrypted discovery
    checkpoints, verified S3 segments and previously observed S3 tips
- **`vault`**
  - **Purpose:** Local projection cache plus device/signing identity material

Event-log reads and writes use the separated stores. Event heads, key epochs,
event bytes, and outbox rows must not be read from any other `IndexedDB` object
store. Vault creation appends genesis directly; projection YAML is never an
event source.

### Checking native cloud history after restart

For Drive, iCloud and GitHub, the `provider_receipts` store keeps a
lower bound on the signed history that the manager previously accepted.
Two rows share a suffix derived from the provider target and
logical log. The `cloud_floor_v1` row holds
a revision digest. The `cloud_ids_v1` row holds the event digests bound
to the exact placement.

The target is the lowercase GitHub owner and repository, the Drive
root folder ID or the CloudKit container, environment and share target.
Rotating credentials for the same target preserves the check. A new
target starts without previous observations.

- **Check.** A listing that changes placement or omits an admitted ID
  fails. A matching record cannot grant access or prove that a provider
  has disclosed newer events.
- **Advance.** After validating the signed graph or confirming a
  publication, extend the record transactionally. A warm manager checks
  the stored revision before reusing its in-memory set. A publication
  must cover the approved inventory plus the confirmed batch. If a
  second tab has already admitted more IDs, refresh before retrying.
- **Remove.** Locking or disconnecting leaves the record intact.
  Successful administrative deletion can retire it only if it has
  not changed since deletion began. Wiping the local database removes
  all receipts.

### Resuming native cloud discovery

After unlock, Rust can restore the last admitted Automerge inventory
and provider state for a vault or keyring log. The checkpoint saves
discovery work. It cannot grant membership, unlock the vault, establish
freshness or acknowledge an outbox entry. A current authenticated
provider read and signed event checks still govern sync.

Reuse requires a nonempty admitted ID set covered by the verified
local log. The manager checks for revocation and matches the device’s
encryption key against the keyring membership, vault roster or
Sentinel participants as applicable. Pending local edits can
make the local log larger than the checkpoint. Restart can still
require reading and verifying the full local history even when the
network returns no changes.

This applies to regular sync for logs the browser holds. Explicit
discovery, joining, recovery and passkey enrollment can still require
a fresh inventory. At startup a keyring card can also fetch the name
of a granted vault that this browser does not yet hold.

#### Storage and protection

The existing `provider_receipts` store uses two additional row prefixes
with the same target and log digest as `cloud_floor_v1`. The database
stays at version 2. No provider credential enters either row.

- **`cloud_resume_v1`** holds the encrypted checkpoint. Rust derives
  an AES-256-GCM key from the device’s private app key with HKDF-SHA256.
  The salt is `nook/local/cloud-checkpoint/v1`. The digest of the target
  and log supplies the HKDF context. Each encryption uses a fresh
  12-byte nonce and the exact history revision as associated data.
  The stored bytes contain the nonce, ciphertext and 16-byte tag.
- **`cloud_stamp_v1`** holds the SHA-256 digest of the stored bytes.
  A writer checks both the history revision and the stamp before
  replacing a checkpoint.
  Two tabs can observe the same event IDs but different change tokens.
  Checking the stamp prevents a stale tab from overwriting the newer
  cursor in that case.

After graph admission or confirmed publication, a changed cursor or
event set can advance the checkpoint. An unchanged cursor and inventory
need no rewrite. Empty inventories and providers without reusable
cursors produce no checkpoint. Advancing the history alone invalidates
a stale checkpoint. Successful remote deletion checks both the stamp
and the history revision before retiring all four local rows.

#### Restoring the inventory

Rust authenticates the local envelope before decoding any Automerge
document. Each nonempty [inventory partition](#native-cloud-inventories) contributes
its ID, a checksum and an uncompressed Automerge document. The reader
checks the target and placement and rejects duplicate partitions. It
requires exactly the previously admitted event IDs, with one independent
addition per event under the expected actor and partition. Unexpected
operations, missing dependencies and values other than `true` invalidate
the checkpoint.

The JSON checkpoint can occupy at most 16 MiB before encryption,
including the Base64 documents and provider state. Each decoded
partition can occupy at most 2 MiB. An inventory that cannot fit
must use authenticated discovery again.

#### Refreshing provider state

- **Drive.** An authenticated `about` request supplies the account’s
  `permissionId`. The manager checks its digest, resolves the folder
  again and resumes the changes feed. The checkpoint binds the log and
  folder to the cursor, file IDs of duplicate copies and event file
  checksums. It excludes unrelated file metadata.
- **GitHub.** The checkpoint binds the authenticated account, repository
  and placement to the commit, tree and event blob SHAs. It follows
  the current default branch, even after a rename. A fresh tip read can
  confirm the tree or start a [pinned comparison](#github). The stored
  revision has no time limit. An unavailable comparison base can
  require a recursive tree read that preserves all previously admitted
  blobs.
- **iCloud.** A custom zone can reuse its sync token only for the same
  share, caller and admitted inventory. A fresh `users/caller` request
  checks the principal before `changes/zone` checks current visibility.
  If the caller endpoint cannot identify a stable account, discovery
  starts without the saved cursor. A different identified caller cannot
  reuse it. The default zone uses queries and has no saved change token.

#### Interruption and failure

- **Interrupted update.** Commit the checkpoint and accepted history
  in one transaction. A crash before commit leaves the previous pair
  available for the next authenticated read. If encryption fails, abort
  the update without writing plaintext.
- **Unreadable checkpoint.** Missing, oversized, corrupt or undecryptable
  state requires a fresh provider bootstrap. Losing a checkpoint does
  not erase the admitted history. A corrupt history record blocks sync,
  as do orphaned rows without a history revision.
- **Provider failure.** An authorization error cannot turn a cached
  inventory into a successful read. Drive allows one fresh bootstrap
  for an expired cursor (`410`). Other feed errors fail the read.
- **CloudKit expiry.** If CloudKit explicitly reports an expired
  restored token, discard the partial index and restart the zone
  feed once in the same operation. Keep the same authenticated caller
  and history checks. A second expiry, an expired in-memory token during
  ordinary sync or another refusal fails the read.

### Reusing S3 segments after restart

The existing `provider_receipts` store holds two kinds of S3 metadata.
Both use keys scoped to the endpoint, region, bucket, prefix and access
key ID. Neither stores credentials, vault contents or access decisions.
The database version stays at `2`.

- **Segments** bind the immutable segment bytes to the placement,
  publisher, segment digest and Automerge head.
- **Observed tips** track the last accepted publisher tips for the logical
  keyring or vault log. Each tip also binds its publisher and placement.
  A new observation must include the previous tips in its chains.
  Discovery checks this condition before returning event IDs. Only
  admission of a verified history or confirmed publication can advance
  the stored tips.
  The read, comparison and update share a transaction so another tab
  cannot silently replace newer observations with an older view.

#### Lifetime and trust

- **Restart, lock or disconnect.** Rows survive the session. Resolve the live
  publisher manifest with current credentials before consulting a row.
  Recheck its digest and scope before following the preceding link.
- **Corruption.** Evict a corrupt segment and report the error. A later sync
  can fetch the exact missing segment after reading the manifest again.
- **Removal.** Cached segments can outlive remote vault deletion. A
  reader needs a live chain referencing them to use them again.
  Clearing the local database removes both kinds of row.

Remembered tips can reject a rollback. They cannot authorize a read or
establish that a publisher has disclosed its latest write. A fresh
device or a replacement access key ID starts without those observations.
Changing the key ID leaves the local signed event history intact.

## Rollout phases

- **0**
  - **Scope:** This ADR
- **1**
  - **Scope:** `nook-replication` causal/replica mechanics plus `nook-event-log` event model, authorization, and projection
- **2**
  - **Scope:** Ed25519 device keys, epoch crypto, actor authorization
- **3**
  - **Scope:** IndexedDB event store, outbox, projection cache
- **4**
  - **Scope:** GitHub / Drive event adapters
- **5**
  - **Scope:** WASM manager + UI
- **6**
  - **Scope:** Provider projection removal — **done** (event log is the only provider write path)

## Testing requirements

Test the signed parent graph and the CRDT projection together.
`are_concurrent(a, b)` holds when neither event is an ancestor of
the other. Merging immutable event IDs must preserve both branches.

These behaviors must be covered by **Rust tests** (~99% of sync correctness). E2e does not substitute.

- **Generic causal ordering, pending parents, union**
  - **Test location:** `nook-replication/src/causal_graph.rs`
- **Generic outbox idempotence and repair planning**
  - **Test location:** `nook-replication/src/replica_store.rs`
- **Concurrent append, both secrets live**
  - **Test location:** `nook-event-log/src/graph.rs`, `nook-event-log/src/projection.rs`, `event_log_workflow.rs`
- **Out-of-order delivery → pending → applied**
  - **Test location:** `causal_graph.rs`, `nook-event-log/src/graph.rs`, `nook-event-log/src/store.rs`, `event_log_workflow.rs`
- **Join event collapses multiple heads**
  - **Test location:** `nook-event-log/src/graph.rs`, `event_log_workflow.rs`
- **Replacement / security conflicts**
  - **Test location:** `nook-event-log/src/projection.rs`, `nook-event-log/src/epoch.rs`
- **Multi-device decentralized union**
  - **Test location:** `event_log_workflow.rs` (harness)
- **Projection replay invariance**
  - **Test location:** `nook-event-log/src/projection.rs` (`assert_projection_permutation_invariant`)
- **Provider outbox + union**
  - **Test location:** `event_log_workflow.rs`, `nook-event-log/src/store.rs`
- **S3 object keys, SigV4 signing, answer classification, listing pages**
  - **Test location:** `nook-core/src/sync/s3_protocol/` unit tests. A
    published AWS SigV4 example pins the signer wiring. The `nook-wasm` S3
    adapter has browser tests in `nook-wasm/src/storage/s3.rs`.

When adding operations or merge rules, add colocated unit tests **and** extend the harness scenarios if multi-device behavior changes.

**Coverage:** `task rust:coverage:check` enforces a combined **90%** line floor
for `nook-replication`, `nook-event-log`, `nook-core`, and `nook-auth2`
(`nook-app/nook-platform/nook-core/coverage-floor.json`). Replication mechanics
(`causal_graph`, `replica_store`) and vault policy modules
(`graph`, `projection`, `store`) are high-priority
for behavior-focused tests when sync semantics change or coverage drops below
90%.

## Related

- [#112](https://github.com/meta-secret/nook/issues/112) — full specification
- [#12](https://github.com/meta-secret/nook/issues/12) — multi-provider platform
- [#52](https://github.com/meta-secret/nook/issues/52) — schema versioning
- [unified-vault.md](../../../../.cortex/docs/architecture/unified-vault.md) — superseded whole-blob model
