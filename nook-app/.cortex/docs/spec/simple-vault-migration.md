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
schema and available local key store format information for each local copy.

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
  run a migration.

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

On Releases, **Check this device** starts a read-only inspection.
Simple also inspects local formats once when the
[startup check](#storage-format-selection) fails, offers an upgrade or
finds pending changes. When several copies exist, startup groups choices
by storage format. Ordinary startup adds no archive lookup or recurring
check.

Inspection works while the vault is locked. It checks the storage
generation, vault and keyring presence, and local key store format on
the current origin. It creates no database, modifies no copy and sends
no observations to a server.
The result omits entries, identifiers and keys. Inspection reads no
ordinary vault or event payloads. Opening the vault still requires
full validation and the appropriate credentials.

The inspector distinguishes the records that establish each observation.

- A snapshot key of the form `vault:<store_id>` in the `vault` object store
  establishes vault presence. The observed database layout selects the storage
  generation’s declared semantic version. The YAML projection and signed events
  have independent schema versions that this check does not read.
- The protected local key store occupies the fixed `local_identity_keyring_v1`
  record in the same object store. IndexedDB supplies the full JSON
  string. Inspection accepts at most 4,194,304 UTF-16 code units.
  Rust reports the format without exposing the contents.
  - **Numeric V1.** The v3.6.0 passkey importer validates the entire encrypted
    store, including identifiers and signing seed envelopes. It never
    decrypts keys. An empty V1 store or a PIN record leaves the format
    unknown.
  - **V2.** Check for `V2` on the root. Inspect each
    `data.entries[].wrappedAppKey` independently. V2 accepts
    `passkey-derived` and `passkey-wrapped-local`. V3 also accepts
    the device passphrase tag `word-pin`. A V2 passkey retains its protection when upgraded to V3.
  - **Unknown.** Unsupported tags, malformed headers and oversized
    records cannot establish compatibility.
- Keyring control records use `identity_event:` keys in the `events` store.
  Their presence supplies evidence of local keyring data even when the
  protected envelope is absent. In that case the check has no envelope version
  to report. It does not read control-event payloads.
- An `outbox:` entry or a nonempty `outbox_index:` list signals pending
  changes. Simple withholds migration but can still recommend a direct
  reader. An empty list (`[]`) leaves eligibility unchanged. A malformed
  index or incomplete scan prevents a migration recommendation.
  The report omits outbox identifiers and contents.

Rust returns the recommendations through WASM. The report stays in
memory. It requires no change to IndexedDB formats, signed events or
network messages.

#### How releases match the local copy

A release tag identifies an immutable reader build. The vault it may open
is a mutable local working copy. Compare what that release can read with
the storage generation actually present. A tag, a newer product version or
an archived copy of the application alone cannot establish compatibility.

- **New builds** report reader capabilities from the shipped WASM.
- **Pinned originals** use a reviewed reader profile in the catalog.
  It binds the exact tag, source commit, path and verified archive or
  file-inventory digest to the layout the build opens directly and the
  predecessors it can migrate. The verified v3.0.1 and v3.1.0 originals
  open the baseline `nook_db` v2 layout with a V1 local key store.
  Neither profile lists any migration sources.

The `simple-browser-keyring-v1` reader rejects version 2 of the protected
envelope even when it recognizes the database layout. The
current `simple-browser-keyring-v2` reader requires V2 for direct access.
For a recognized V1 passkey store in the baseline layout, a V2 build
targeting that same layout cannot open the copy. A build targeting
isolated storage can offer the upgrade when its migration path is
available. The startup check still validates the full source.
Browsing releases and checking this device leave the store untouched.

The report groups exact releases by physical storage generation. One group
can contain a vault, a keyring, or both. It neither enumerates keyrings
nor provides a separate verdict for each vault item. Each row names the
selected local data and shows its observed versions where available.
In the archive, **Open Nook** opens the named release. A row with a
verified upgrade path offers **Review migration** instead.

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

### Choosing a release for a local copy

Rust checks each copy separately. Releases can offer either or both
actions for the selected copy.

- **Open in Nook** names the highest archived version
  verified to read that format directly. It opens the exact release
  on the same origin. The user still needs the original credentials.
- **Review migration** opens the highest archived version with a verified
  migration path for that copy. If no archived version qualifies, a Simple
  build that supports the upgrade offers **Review migration in this app**.
  The unified development app can only recommend archived releases.
  The destination checks the source before asking for consent.

For example, a Simple preview may list only v3.0.1. That release can open
a baseline copy with a supported V1 passkey store. The preview can offer
an upgrade to isolated storage if the destination is empty or missing
and the check finds no blocker.

The latest release may support neither action. An unavailable archive
prevents named release recommendations. Simple can still check its own
compiled migration capabilities. An unknown format never qualifies as a
match.

### Opening a retained original

The **Copy → Verify → Activate** diagram shows when the writable target
changes. **Open original Simple release** selects the pinned original
only when Rust reports a direct match for the selected copy. When several
copies are visible, Releases selects an active copy first if one exists.
A staged copy has no direct-open link. If a surviving predecessor has a
direct match with the original release, the staged copy’s prompt directs
the user to select that predecessor to open it.

- **Before cutover.** A staged target is still a candidate. Failed
  activation leaves the source in place. Access still requires
  a compatible reader and usable credentials.
- **After cutover.** The same requirements apply to any surviving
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

Simple checks the local storage layout automatically on startup before
unlock. The production writer targets `nook_simple_generation_2` on the
current origin. Simple v3.6.0 used the baseline database `nook_db`
introduced in v3.0.1. Eligibility depends on the records stored there.

- **Active target.** Open the isolated database directly. Later changes
  in the original database do not trigger another import.
- **Empty profile.** Initialize isolated storage without a prompt.
- **Committed upgrade.** Startup can finish activation of the sealed
  copy matching the published locator without asking again.
- **Eligible baseline.** Show the upgrade offer before copying data.
  Close tabs running older releases to avoid independent edits after
  activation. An old tab can still write to the original database.
  **Create upgraded copy** authorizes the conversion. **Not now** pauses
  startup without migrating. The user can reconsider or open a matching
  release when one is available. Returning to the current app checks again.
- **Pending changes.** If a matching direct reader exists, offer it so
  the user can finish syncing. Withhold migration until the outbox clears.
- **Failed format check.** Keep the error visible and offer **Check again**.
  Show [matching releases](#choosing-a-release-for-a-local-copy) only
  when the separate inspection finds one. Exclude the current release path
  and any release matching the running build’s tag and commit.
  A format match cannot prove the vault contents are valid. A migration
  link opens another release for its own check. It cannot authorize a copy.
- **Blocked or failed upgrade.** Keep the original available to a
  compatible release. Report the problem and allow a fresh check on
  reload. Never treat unreadable data as a new profile.

The [IndexedDB layout](../../../nook-platform/nook-wasm/src/storage/indexed_db.rs)
includes device records, signed events, encrypted projections, provider
receipts and the outbox. A YAML file alone cannot reconstruct these stores.
The startup check is independent of the optional Releases inventory.

```mermaid
flowchart LR
    Old["Baseline-targeting release"] --> Source[("Original nook_db")]
    Source -->|"Read five stores"| Migration["Rust migration"]
    Migration -->|"Stage eligible records"| Candidate[("Generation 2")]
    Candidate -->|"Read back"| Verify["Compare against converted image"]
    Verify -->|"Pass and activate"| Current["Open in isolated-layout release"]
```

### Saving an existing baseline vault

The [projection writer](../../../nook-platform/nook-core/.cortex/docs/architecture/vault-schema-versioning.md#saving-a-projection-in-place)
requires tagged V2 for ordinary saves. A label edit preserves signed events
and the local key store. Only the explicit upgrade can convert the
[supported baseline records](#preservation-condition).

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

Rust derives the expected target from the complete source snapshot.
The conversion supports the following Simple v3.6.0 records.

- **Protected keys.** Convert numeric version 1 at
  `local_identity_keyring_v1` to a tagged V2 local key store.
  Wrap each passkey-derived (3) or passkey-wrapped-local (4) record in
  the current wrapped-key envelope. Preserve device and keyring identifiers, passkey
  parameters, ciphertext and encrypted signing seeds.
- **Vault projections.** Convert flat YAML with `schema_version: 1` to
  tagged V2 at the same `vault:<store_id>` key. Preserve the vault
  identity, label, revision, architecture and encrypted records.
  Validate each ciphertext field before staging. Public labels and
  identifiers can remain readable. The projection remains a cache.
  It cannot supply missing events.
- **Keyring events.** Verify the flat schema 1 event before encoding it
  in a V2 envelope. Its V2 provenance is `Unrecorded` because v3.6.0
  collected no site evidence. Preserve the canonical signed body, event
  ID and signature. Never infer a site from the migration origin.
- **Other admitted records.** Preserve each value exactly, including
  signed schema 3 vault events, the keyring directory and already
  current records. Preserve recorded provenance on V2 keyring events.

Read back the staged image. Require exactly the expected store names,
record keys, storage types and values. A present empty value differs
from an absent key. Compare the source separately with its original
snapshot before publishing. Bind the stage to its source database.

### Publication

1. The isolated writer acquires an exclusive, same-origin Web Lock for
   migration. Baseline releases can continue using their database.
2. Read all five baseline stores in one IndexedDB transaction. Validate
   keyring directory and local key store bindings, supported vault documents, and stored event
   envelopes. Apply the supported conversions. Stage the candidate,
   seal it and read it back from storage.
3. Compare the sealed candidate with the expected complete image. Record
   its fingerprint so publication identifies the exact candidate checked.
4. In one baseline write transaction, compare the source rows with the
   original snapshot. Any change aborts the commit. On equality, publish
   the sealed candidate's locator in the baseline projections store.
5. In a target write transaction, recheck the fingerprint and mark the
   candidate active before ordinary writes. If publication completed before an interruption, the next open
   may activate only the candidate matching the recorded locator.

An interruption preserves the baseline database. A staged candidate
without a cutover locator remains separate from ordinary writes. Once
active, generation 2 receives the isolated release's local writes.
Both generations remain after the first transition.

### Local cleanup

Settings offers manual cleanup for a managed predecessor only when all of
the following hold.

- `GenerationStateV2` requires `retained:<digest>` with the SHA-256
  fingerprint of the complete cutover image. At least two newer sealed
  predecessors remain available alongside the current generation.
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

Readback verifies the converted records without unlocking the vault.
It cannot establish passkey availability or provider access. Publication
depends on browser transaction ordering and SHA-256 collision resistance.
The next unlock still requires the original credentials.

### Keyring and provider scope

Ordinary unlock requires a tagged V2 store with supported wrapped keys.
The [baseline conversion](#preservation-condition) runs locally in Rust
without decrypting secrets or changing the passkey. It leaves remote
objects intact. [Provider reads](../../../nook-platform/nook-event-log/.cortex/docs/architecture/keyring-control-log.md#reading-a-keyring-event-envelope)
can verify flat v3.6.0 keyring events independently of the local
upgrade. Reading a provider never authorizes local migration.

Keep unsupported data in the original database. Block migration for
any of the following conditions.

- Legacy PIN protection, V1 wrapped keys inside V2 or plaintext signing seeds.
- A directory that fails current validation, including grants without a
  recognized key epoch. Each protected key must match a directory entry.
- Unknown vault rows or unreadable pending operations.
- Unsupported event schemas, invalid signatures or mismatched identifiers.
- Plaintext search catalogs or malformed encrypted buckets.

Pending outbox entries also block cutover because two
writers could deliver the same queued work. Sync those edits in the
original release before reopening the current app.

Browser provider credentials live in `nook_auth`. Local-folder grants
live in `nook_file_sync`. Both are separate origin-scoped databases.
Local writes do not transfer directly between databases. Both copies
can still exchange changes through a shared provider when their readers
support those events. Opening an archived release shows the original
database’s current contents. It cannot recover a secret saved only in
generation 2.
