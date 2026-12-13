# Simple Vault release compatibility

A release identifies an application build. A vault generation identifies a
browser-local storage layout. Several releases can use the same generation.
The event schema identifies the rules for reading a signed event. See the
[release version and durable format policy](../../../nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#choosing-a-release-version).

## Release addresses

The production entry point is `https://simple.nokey.sh/`. The in-app
Releases route is `/releases/`. Each new build has its own
`/releases/<tag>/` directory, including the patch number. For example,
`/releases/v3.1.0/` would select exactly the build tagged `v3.1.0`.
Use the full tag for a prerelease, such as `v3.1.0-rc.1`.

For a stable tag, a flat hostname such as `simple-v3-1-0.nokey.sh` redirects
to the exact release path on `simple.nokey.sh`. The browser executes the vault
there. The release can open a database on that origin.

### Running build and available releases

Simple serves its application shell at `/releases/` and `/releases/ru`.
Direct navigation opens the screen without unlocking or migrating a vault.
Opening the chooser from a pinned release navigates to the current chooser
on the same origin. The archived vault app continues to use its own assets
at its release address. The chooser reads its running build’s identity from
the `nook-release-build` stamp in the loaded document. It reads the
available releases separately from the same origin's `/releases/index.json`.
Fetching a newer catalog while a tab remains open cannot change the identity
of the build already running.

- **Production release.** The stamp gives the exact tag, version, and source
  commit. An available release is marked as running only when the stamp's
  tag and commit both match that entry.
- **Preview or development.** The stamp identifies the deployment channel
  and source commit. New channel stamps include the nearest Simple release tag on the source commit’s first-parent history. The app displays that semantic version with Git build metadata identifying its source revision. Older channel stamps leave the version unknown. A preview also carries its deployment identifier. A preview can offer v3.0.1 at `/simple/` while running
  a different build. Sharing a commit with a tag does not turn the preview
  into a production release.
- **Unknown build.** Missing or inconsistent provenance leaves the running
  build unidentified. The presence of a catalog entry cannot supply the
  missing evidence. A malformed inventory leaves the identity independently
  available while the release list reports an error.

**Running app** shows the app version and the vault schema this app writes.
**Build details** includes the release tag or build channel, keyring reader
profile, and available provenance.

**Vault and keyring on this device** shows **Not checked** until the user
selects **Check this device**. The results identify the observed vault storage
schema and available keyring format information for each local copy.

A unique highest semantic version identifies the latest available release.
Build metadata alone cannot distinguish two versions of equal precedence.
An older release can be running while a newer one appears in the catalog.
Opening a pinned release keeps the current Simple origin.

### Which releases appear first?

The default list includes the v3.0.1 baseline, releases that first introduce
a supported vault format transition in a stable build, and the latest
available release. A
release can qualify for several reasons and appears once. Expand a version
to inspect its details. When other releases are available, **All versions**
opens the searchable archive, including patches that use the same vault
format. **Release highlights** restores the initial list.

The release catalog describes the published software. Opening a vault also
requires information from the browser.

- **Which release introduced a migration?** The compiled WASM in each new
  release reports its ordered format lineage through `simple_vault_format_lineage()`.
  The catalog records it in `vaultFormatLineage` and includes `releasedAt`
  when the matching GitHub Release has a verified publication time.
  Rust compares RFC 3339 publication times across stable releases. It marks
  the first stable release for a transition only when the evidence identifies
  it uniquely. An earlier archive with unknown lineage, a missing timestamp,
  or a tie can leave that milestone undetermined. Prereleases remain in the
  full archive. Another patch can use the same lineage without adding a milestone.
- **Does this vault need migration now?** The selected build checks the
  local vault against its target format when opening it. A matching vault
  opens directly. When a supported predecessor needs conversion, the app
  offers migration and waits for consent. Browsing Releases does not
  run a migration. [Obsolete key cleanup](#identity-and-provider-scope)
  runs separately at database entry.

For example, a build reporting `["baseline"]` uses the v3.0.1 format.
A build reporting `["baseline", "isolated"]` targets isolated storage and
supports migration from baseline. Both a vault already converted to isolated
storage and a baseline vault may open the same release picker.

The build binds its reported lineage to the digest of the shipped WASM.
The frozen v3.0.1 baseline is identified by its exact tag and commit. An
archived build without format evidence remains selectable.

Only the matching published GitHub Release’s `published_at` supplies the
catalog’s `releasedAt`. For v3.0.1 that instant is `2026-12-05T22:26:15Z`.
Publishing the current build can establish an order before it establishes
a date.

- At staging, a single confirmed current draft has `publicationPending: true`
  and no `releasedAt`. It follows the already published releases. If this
  stable build uniquely introduces a recognized transition, it appears among
  the release highlights immediately. A patch using a previously published format
  leaves that format’s original milestone in place.
- A historical entry missing its date has unknown publication order. It can
  prevent attribution when it could have introduced the same transition.
  Its exact link remains available.
- A subsequent catalog build can record the current release’s date after
  publication. Tag creation, commit and asset upload dates do not establish
  when a release became public.

### Checking a locked vault against archived releases

Opening Releases shows the archive catalog. Inspecting this browser’s
vault requires selecting **Check this device**. Inspection works while the
vault is locked. It checks the local storage generation, vault/keyring
presence and top-level keyring version on the current origin. It creates
no database, modifies no copy, and sends no observations to a server.
IndexedDB supplies the fixed keyring record to read its top-level version.
The result omits entries, identifiers and keys. It reads no ordinary vault
or event payloads. Normal opening must still validate the data and use
the required credentials.

The inspector distinguishes the records that establish each observation.

- A snapshot key of the form `vault:<store_id>` in the `vault` object store
  establishes vault presence. The observed database layout selects the storage
  generation’s declared semantic version. The YAML projection and signed events
  have independent schema versions that this check does not read.
- The protected local keyring occupies the fixed `local_identity_keyring_v1`
  record in the same object store. The bounded WASM inspection skips
  entry contents. It recognizes `version: V2` with `data.entries`.
  Numeric legacy headers report an unknown format. The picker reports
  inventory ID `2` for format `2.0.0`. A matching header cannot prove that
  each nested `wrappedAppKey` has the required V2 tag.
  A readable future discriminator can be reported even when its semantic
  version is unknown. An unreadable envelope leaves its version undetermined.
- Keyring control records use `identity_event:` keys in the `events` store.
  Their presence supplies evidence of local keyring data even when the
  protected envelope is absent. In that case the check has no envelope version
  to report. It does not read control-event payloads.

The Rust/WASM report lasts for the device check. This presentation change
requires no migration of IndexedDB records, signed events, or network messages.

#### How releases match the local copy


A release tag identifies an immutable reader build. The vault it may open
is a mutable local working copy. Compare what that release can read with
the storage generation actually present. A tag, a newer product version or
an archived copy of the application alone cannot establish compatibility.
New builds report their reader capabilities from the shipped WASM. For
the pinned originals, the catalog binds a reviewed reader profile to the
exact tag, source commit, path and verified archive or file-inventory
digest. The profile identifies which layout the build opens directly and
which predecessors it can migrate. The verified v3.0.1 and v3.1.0
originals open the baseline `nook_db` v2 layout with keyring envelope
v1. Both profiles have an empty list of migration sources.

The `simple-browser-keyring-v1` reader rejects version 2 of the protected
envelope even when it recognizes the database layout. The
current `simple-browser-keyring-v2` reader accepts only V2. Neither
browsing releases nor checking this device rewrites an older keyring.

The report groups exact releases by physical storage generation. One group
can contain a vault, a keyring, or both. It neither enumerates identities
nor provides a separate verdict for each vault item.

The row names the selected local data and shows its observed versions where
available. **Open Nook** opens the release named in that row.

- **Direct reader.** The exact build can route to this generation and recognizes
  the observed envelope. Normal unlock and integrity checks still apply.
- **Upgrade after confirmation.** The row identifies the destination vault
  storage schema. A verified conversion path exists and its target is
  available. The source must be active and the target visibly missing or
  empty. Normal migration separately asks for consent and checks the source.
- **Cannot open the selected local copy.** Verified reader capabilities rule out this copy’s
  namespace or envelope. A separately occupied or retired target also
  prevents migration into that target.
- **Unverified compatibility.** The browser cannot inspect enough metadata, the archived
  reader lacks sufficient evidence, or the storage state is ambiguous.
  Recovering a staged copy requires the normal cutover path.

### Opening a retained original

The **Copy → Verify → Activate** diagram shows when the writable target
changes. **Open original Simple release** selects the pinned original
only when Rust reports a direct match for the selected copy. When several
copies are visible, Releases selects an active copy first if one exists.
A staged copy has no direct-open link. If a surviving predecessor has a
direct match with the original release, the staged copy’s prompt directs
the user to select that predecessor to open it.

- **Before cutover.** A staged target is still a candidate. If migration
  fails before activation, the source remains usable with its reader.
  A failed attempt supplies no evidence of a completed migration.
- **After cutover.** An older reader can reopen its own surviving
  predecessor. Edits made after migration belong to whichever local copy
  received them. Opening the predecessor neither restores nor merges
  later data from another generation.
- **Missing local copy.** A retained release supplies program files. Its
  archive cannot recreate a removed or retired database, a credential or
  a missing provider replica.

### Publication and availability

The release publisher records the original Simple distribution in a compressed
GitHub Release asset. It checks each site's release tag, commit, and Simple app
identity before staging the archived files on the current Pages deployment.
When a GitHub Release already contains an archive, its digest must agree.
The publisher refuses a replacement with different bytes.
The source commit identifies the code. The compressed bundle retains the
files that shipped.

The catalog starts with Simple v3.0.1. Its original application and UI
open at `/simple/` on the Simple origin. Subsequent releases use their pinned `/releases/<tag>/` paths.
The development catalog at `simple.dev.nokey.sh/releases/` serves the
corresponding preserved development build at `/simple/` on its own origin.

### Credential scope

Simple supplies the current hostname as the WebAuthn relying-party ID during
device setup and unlock. A passkey created at `simple.nokey.sh` can
unlock from a release path on the same origin. Executing the same code at
`v3.simple.nokey.sh` changes the requested identifier. That hostname also has
its own IndexedDB. The production alias `simple.meta-secret.io` retains its
own credential scope. See [application isolation](vault-app-isolation.md).

Every same-origin archive runs with the browser permissions of the current
Simple origin. Archived JavaScript can access origin storage, including
databases from other generations. A release path and a database name provide
application routing. Only trusted release artifacts belong on that origin.
The stable host applies its current HTTP security policy to the pinned
frontend.

## Storage format selection

Simple v3.0.1 establishes the baseline format in the IndexedDB database
`nook_db`. A release targeting that format opens the database in place.
The release tag can change without prompting for migration. The first
implemented transition applies when a later writer explicitly targets the
isolated database `nook_simple_generation_2`. Its WASM build selects the
`next-vault-generation` feature. The source contains device identity
records, local vault records, signed events, encrypted projections, provider
receipts, and the outbox. A YAML projection by itself cannot reconstruct
these stores. A writer targeting the isolated format can initialize an empty
profile directly. It needs consent to migrate a populated baseline. See the
[IndexedDB layout](../../../nook-platform/nook-wasm/src/storage/indexed_db.rs).

```mermaid
flowchart LR
    Old["Baseline-targeting release"] --> Source[("Original nook_db")]
    Source -->|"Delete obsolete singleton keys"| Cleaned["Cleaned source"]
    Cleaned -->|"Read five stores"| Migration["Rust migration"]
    Migration -->|"Stage eligible records"| Candidate[("Generation 2")]
    Candidate -->|"Read back"| Verify["Compare against source"]
    Verify -->|"Pass and activate"| Current["Open in isolated-layout release"]
```

### Saving an existing baseline vault

Simple v3.0.1 needs a V1 projection. A current build can read it into
the latest Rust types and still preserve its format when saving changes
or editing its label in place. The [projection writer](../../../nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#saving-a-projection-in-place)
checks the existing destination. New projections, existing V2 projections
and saves in the isolated layout use V2.

A projection save leaves the keyring and signed events untouched.
Keeping a V1 projection cannot make a V2 keyring readable by v3.0.1.

### Crossing more than one layout

One consent covers the path from the stored layout to the writer target.
Rust applies each declared adjacent transition in order and validates the
intermediate result before advancing. For example, a five-layout chain
from v1 to v5 runs v1 → v2 → v3 → v4 → v5. These are consecutive
storage layouts in the example. The current compiled layouts are
`baseline` and `isolated`.

- A vault already on v3 starts at v3 → v4. A vault on the target
  layout opens directly. A compatible change to a schema’s semantic
  version can keep the same layout.
- A missing, duplicated or nonadjacent transition invalidates the plan.
  Rust verifies each pair of input and output images before proceeding.
  An invalid input or a failed intermediate check stops the upgrade before
  staging the final candidate. The source remains available. Only a verified final
  target may become writable. No intermediate layout becomes the user’s
  active vault.
- A failed attempt can retry from the original source. The storage
  adapter’s cutover checks still apply if the source changes before
  publication or the process stops after recording the target locator.

### Preservation condition

After [startup cleanup](#identity-and-provider-scope), model the source
as a finite map from a pair of store name and record key to
the stored value. Rust preserves each value's storage type, including a text
list or a byte array. A target passes the preservation check exactly when its
key set equals the source key set and each corresponding value compares
equal. An empty value is a present record. Moving a value to another key or
store changes the map. Reject plaintext search catalogs and malformed
encrypted buckets. Check the ciphertext fields in each vault projection
before copying it. Public labels and identifiers can remain readable.

For a signed event, equality preserves the original encoded event bytes.
Its event ID, parents, signature, and encrypted payload retain their values.
Readers apply the event's original schema and signature checks.
The same equality preserves the wrapped device identity used by the unlock
path. Passkey availability still depends on the browser and authenticator.

Copy the admitted V2 keyring unchanged during a layout change. Reading
an older [signed event](../../../nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#migrating-one-persisted-object)
can produce the current Rust type in memory. Only a separate write
uses the current encoding.

### Publication

1. The isolated writer acquires an exclusive, same-origin Web Lock for
   migration. Baseline releases can continue using their database.
2. Read all five baseline stores in one IndexedDB transaction. Validate
   keyring relationships, supported vault documents, and stored event
   envelopes. Stage the candidate, seal it, and read it back from storage.
3. Compare the sealed candidate with the expected complete image. Record
   its fingerprint so publication identifies the exact candidate checked.
4. In one baseline write transaction, compare the source rows with the
   original snapshot. Any change aborts the commit. On equality, publish
   the sealed candidate's locator in the baseline projections store.
5. In a target write transaction, recheck the fingerprint and mark the
   candidate active before ordinary writes. If publication completed before an interruption, the next open
   may activate only the candidate matching the recorded locator.

An interruption leaves the baseline database usable. A staged candidate
without a cutover locator remains separate from ordinary writes. Once
active, generation 2 receives the isolated release's local writes.
Both generations remain after the first transition.

### Local cleanup

Settings offers manual cleanup for a managed predecessor only when all of
the following hold.

- Its retention marker records the SHA-256 fingerprint of its complete
  cutover image. At least two newer sealed predecessors remain available
  alongside the current generation.
- Its current image matches that fingerprint. A later independent edit keeps
  the copy outside cleanup, even when the provider outbox is empty.
- The candidate passes validation inside an exclusive IndexedDB version
  change. A pending provider write blocks retirement.

Empty or staged candidates consume no retention slots. A missing seal
makes a predecessor ineligible. Ordinary cleanup leaves the original
`nook_db` alone because v3.0.1 can still write to it independently. The
first upgrade has no eligible managed predecessor.

After confirmation, cleanup acquires the migration Web Lock. If another
tab blocks the version change, close that release before trying again.
The exclusive transaction compares the image against the seal again before
dropping the five data stores. It also writes a retired marker that prevents
the generation from reopening as fresh.

A full local-data wipe from the baseline-targeting release clears the
baseline vault stores. That release has no authority over future generations.
An isolated-targeting release can erase the baseline and every managed vault
database it knows, including active data, staged candidates, and retirement
markers. The wipe on either build affects this browser origin. Provider
replicas remain on their provider.

### Verification boundary

The transformation preserves the stored inputs to existing readers. Its
correctness argument assumes the same credentials, readers, and external
inputs. A readback tests the candidate against the expected map. Equality checks
scan all copied rows. Publication depends on browser transaction ordering
and SHA-256 collision resistance. Remote availability
depends on the provider.

### Identity and provider scope

**Breaking change.** Startup deletes obsolete identity records even
while locked, before migration or unlock. In each existing `nook_db`
and `nook_simple_generation_2` database, delete these keys from the
`vault` store without reading their values. Repeat before upgrade.

- `signing_seed`
- `device_identity_secret`
- `device_identity_wrapped`
- `device_id`
- `identity_record_v1`

Never salvage, compare or copy these values. Stop on a cleanup failure.
Leave the current keyring, identity directory, vaults, signed events
and unrelated rows intact. The read-only release inspector does not
perform cleanup.

**Re-enrollment.** The current build requires a V2 keyring with V2
passkey records. It cannot unlock or recover a PIN identity, a V1
keyring or a V1 wrapped key inside V2. Unsupported records can block
setup. For disposable development data, use a fresh browser profile
and enroll with a PRF-capable passkey. To reset a disposable profile
in place, clear only the test origin's site data. This deletes local
vaults too. Re-enrollment alone cannot restore access to prior data.

Pending outbox entries also block cutover because two
writers could deliver the same queued work. Sync those edits first.

Browser provider credentials live in `nook_auth`. Local-folder grants
live in `nook_file_sync`. Both are separate origin-scoped databases.
The original and migrated apps can still reach the same provider. A local
migration does not isolate writes to that provider. An archived release can
change its legacy database independently of later local edits. Opening it
after migration shows the legacy database's current contents. It cannot
restore a secret that was first created in generation 2.
