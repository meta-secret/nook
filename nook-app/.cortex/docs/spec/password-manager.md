# Nook Password Manager Specification

## Overview

This document defines the functional and technical specifications for Nook's Zero-Knowledge Password and Secret Manager.

Status: Active product authority with historical storage sections. Claims that
provider credentials or storage mode persist in `localStorage` describe
migration input only. Current app-scoped provider state is sealed by Rust/WASM
and persisted in IndexedDB as defined in
[Auth Providers, Sync, and Login UX](../../../nook-platform/.cortex/docs/architecture/auth-providers.md).

---

## 1. Product Overview & Goals

The Nook Password Manager is a client-side, zero-knowledge secret vault. It enables users to secure and organize credentials locally in their browser or synchronize them to their private GitHub repositories.

The product promise is: **Your device is the key.** There is no master password;
approved devices unlock the vault. Nook provides passwordless access to your
secrets while keeping the model decentralized: your secrets, your storage, your
keys.

### Core Goals

- **Zero-Knowledge Architecture:** Plaintext credentials and encryption keys must never leave the user's browser or be sent over the wire in unencrypted form.
- **Stateless UI:** The frontend components act only as a view shell. All state mutation, serialization, validation, password generation, and cryptographic operations are encapsulated in Rust (`nook-core` + `nook-wasm`).
- **Portable Backends:** Support local browser storage (IndexedDB) and remote git-backed repositories (GitHub API) with a unified connection flow.
- **Age Compatibility:** Secret values are armored age ciphertext. Vault projections and event files are human-readable YAML.

---

## 2. Detailed User Flows

```mermaid
flowchart TD
    ConfigLogin["1. Config & Login"] -->|"Success"| SecretVault["2. Secret Vault"]
    SecretVault -->|"Decryption fails / Key mismatch"| ConfigLogin
    SecretVault --> PasswordGen["3. Password Gen/Sync"]
```

### A. Login & Storage Provider Flow

1. **Device protection gate:**
   - Before provider credentials or device keys are loaded, the user creates or authorizes passkey-backed WebAuthn PRF protection, or a local PIN fallback when PRF is unavailable.
2. **Login gate (vault locked):** If no saved providers exist, the user sees a provider list (Local, GitHub). This is the primary entry point — not a settings page.
3. **First-time setup:** User picks a storage provider. GitHub requires a one-time PAT entry; local needs no credentials. On successful connect, the provider (including a device-sealed GitHub PAT) is saved to IndexedDB (`nook_auth`). The vault is created with **device keys** as the default unlock method.
4. **Return visits:** The login gate shows device-key unlock.
   - Device-key unlock starts passkey authorization directly when a wrapped passkey identity is present.
   - PIN input, passkey recovery, and failed/cancelled attempts use the device-protection gate.
   - After device authorization, the vault may auto-unlock when device keys work.
   - See [auth-providers.md](../../../nook-platform/.cortex/docs/architecture/auth-providers.md) §3.
5. **Authenticated navigation:** see [unified-workspace.md](unified-workspace.md). The **Vault** page lists saved items. **Devices & onboarding** holds the enrolled-device roster, join approvals, and one-time invite codes. **Sync** lists storage providers and reconnect; **Import** holds the password-manager imports.
   - On desktop, the fixed authenticated shell owns vertical content scrolling.
     On mobile, the min-height shell may use document scrolling.
   - Expanded security guidance keeps its full content height.
   - Every recommendation and action remains reachable while the page bar and the management navigation stay visible.
6. **Encryption keys (auto-managed):**
   - Before first connect, the user creates passkey-PRF protection or, when PRF is unavailable, a local PIN wrapper.
   - Rust/WASM derives the AES key and stores the device private key as `device_identity_wrapped`.
   - On connect, vault keys are generated and written to the vault file.
   - GitHub only stores the encrypted vault file.
7. **Vault connection:** Rust validates storage mode and PAT before I/O, loads/decrypts the vault, or initializes empty storage.
8. **Future:** Sync providers replicate one local vault with version-based reconciliation — see [unified-vault.md](../../../nook-platform/.cortex/docs/architecture/unified-vault.md).

### B. Managing Vault Secrets

1. **Secrets List:** Plaintext secrets are listed alphabetically by key (service name).
2. **Search / Filter:** A search bar filters secrets in real-time. Filtering runs in `nook-core` (`filter_secrets`) via WASM — labels only, case-insensitive substring match.
3. **Secret Visibility Toggle:** Secret values are masked as dots by default. Users can toggle reveal per row.
4. **Copy to Clipboard:** Browser clipboard API (UI-only).
5. **Adding Secrets:**
   - The user enters a key (label) and value.
   - Rust validates non-empty label (trimmed) and non-empty value.
   - Clicking **Save Secret** inserts into the in-memory session, encrypts **only the changed record**, updates the armored cache, serializes to YAML, and writes to storage.
   - Website passkeys enter the vault through the authenticated extension
     WebAuthn flow or an explicit import from a supported manager. Rust
     rejects attempts to construct one from ordinary form fields. See
     [passkey-manager.md](../../../nook-web/nook-web-extension/.cortex/docs/architecture/passkey-manager.md).
   - The type picker still lists Passkey so users can discover that creation
     starts from a website's WebAuthn request through the paired extension. It
     opens guidance, never a credential-entry form. Existing passkeys appear as
     read-only RP/account metadata and can be deleted, but never revealed,
     copied, or edited as raw key material.
6. **Editing secrets:** The UI opens supported vault items in edit mode.
   - Saving calls the Rust-owned `replace_secret` operation through `nook-wasm`.
   - Replacement validates, encrypts, and persists the new record atomically.
   - Passkey private material remains non-editable.
7. **Deleting Secrets:**
   - Removes the record from session and armored cache, re-serializes YAML, and saves — no full-vault re-encryption.
8. **Importing from password managers:**
   - For password-protected files, enter the export or database password
     after choosing the file. Leave the password blank for plain exports.
     A failed attempt allows a retry with the same file.
   - The user selects a plaintext or password-protected Bitwarden JSON
     export. Account-restricted exports are unsupported.
   - Rust parses the export and maps:
     - Bitwarden login items → Nook logins
     - Bitwarden secure-note items → Nook secure notes
     - Bitwarden card items → Nook credit cards
     - Bitwarden identity items → Nook personal data records
   - SSH keys and other unsupported types are counted and skipped.
   - Personal data imports for every provider follow the
     [personal data import rules](../../../nook-platform/nook-core/.cortex/docs/spec/personal-data-items.md#import).
   - The user can select an unencrypted LastPass generic CSV export.
     LastPass encrypted files are unsupported.
   - Rust validates the canonical CSV columns.
   - Rust maps normal rows to Nook logins.
   - Rust maps `Address`, `Passport`, `Driver's License`, `Social Security`,
     `Membership`, and `Bank Account` typed `http://sn` notes to personal data
     records, and `Credit Card` notes to credit cards.
   - Rust maps other `http://sn` rows to Nook secure notes.
   - Rust preserves grouping, favorite, and optional TOTP metadata in encrypted notes.
   - The user can select an unencrypted KeePassXC CSV export.
   - Rust requires the canonical `Group`, `Title`, `Username`, `Password`, `URL`, and `Notes` columns.
   - Rust maps credential rows to Nook logins.
   - Rust maps note-only rows to Nook secure notes.
   - Rust preserves group and title metadata in encrypted notes.
   - Rust converts valid `otpauth://` TOTP values into authenticator items.
   - Rust keeps other TOTP settings strings in notes.
   - Nook reads logins and secure notes from unencrypted Keeper CSV exports.
   - The Keeper and KeePassXC importers accept KDBX 4.0 and 4.1 databases
     protected by a password alone. Databases requiring a key file or
     hardware key are unsupported. The KDBX file limit is 64 KiB with
     gzip compression or 16 MiB without it. KDBX imports include logins, secure
     notes and supported TOTP URLs. They skip attachments, custom fields,
     history, deleted items and passkeys.
   - KDBX files with legacy binary attachments in XML metadata or public
     plugin data are unsupported. The importer limits AES-KDF to 1–10,000,000
     rounds. Argon2d and Argon2id allow 1–64 passes, 1–16 lanes and up to
     128 MiB of memory. Memory multiplied by passes cannot exceed 1 GiB.
   - The user can alternatively select an unencrypted 1Password 1PUX archive.
   - Rust validates the bounded ZIP archive and format metadata.
   - Rust reads `export.data` in memory without extracting attachments.
   - Rust maps Login and Password items to Nook logins.
   - Rust maps Secure Note items to Nook secure notes.
   - Rust maps Credit Card items to Nook credit cards.
   - Rust maps Identity, Passport, Driver License, Social Security Number, Membership, and Bank Account items to personal data records.
   - Attachments, passkeys, SSH keys, and other unsupported categories are skipped.
   - The user can alternatively select an unencrypted Apple Passwords CSV export or a Safari browsing-data ZIP that contains a passwords CSV.
   - Rust validates the canonical `Title`, `URL`, `Username`, and `Password` columns.
   - Rust maps each row to a Nook login.
   - Rust preserves `Notes` and title metadata.
   - Rust converts valid `OTPAuth` values into standalone authenticator items.
   - Safari ZIP entry names may be localized.
   - Nook prefers `Passwords.csv`.
   - Nook otherwise accepts any CSV whose headers match Apple's schema.
   - Passkeys, Wi-Fi passwords, Sign in with Apple accounts, bookmarks, history, extensions, and Safari payment-card JSON are not imported.
   - The user can scan Google Authenticator account-export QR codes with the camera or select QR-code images.
   - Rust decodes the `otpauth-migration://` protobuf payloads in memory.
   - Rust requires every part of a multi-code batch before committing.
   - Rust converts supported TOTP accounts into standalone authenticator items.
   - Rust counts unsupported HOTP or algorithm variants as skipped.
   - The user can alternatively select an unencrypted Chrome-family password CSV export.
   - Rust requires the portable `url`, `username`, and `password` columns.
   - Rust accepts optional `name`/`title` and `note`/`notes` metadata.
   - Rust maps each non-empty row to a Nook login.
   - Header order, case, BOMs, spaces, underscores, and hyphens are normalized.
   - Chrome, Chromium, Brave, and Edge exports share one import path.
   - Browser passkeys and non-password autofill data are not included.
   - The user can select an unencrypted Dashlane CSV or CSV ZIP export.
   - Rust accepts a single credentials, secure-notes, payments, IDs, or personal-info CSV.
   - Rust also accepts a ZIP that contains those category files.
   - Credential rows map to Nook logins.
   - Valid `otpSecret`/`otpUrl` values become standalone authenticator items.
   - Secure-note rows map to secure notes.
   - `credit_card` payment rows map to credit cards.
   - IDs, personal-info name and address rows, and `bank` payment rows map to personal data records.
   - Alternate usernames and categories are preserved under a Dashlane notes section.
   - Wi-Fi, passkeys, attachments, encrypted DASH archives, and Credential Exchange transfers are not imported.
   - A Proton Pass ZIP must contain exactly one recognized data file.
     Nook recognizes plain JSON at `Proton Pass/data.json` and encrypted
     `data.pgp` at the archive root or in a folder. Users can also select
     the plain JSON or armored PGP file directly. Nook rejects unsupported
     or unauthenticated PGP messages.
   - Nook processes Proton exports in memory. The input limit is 128 MiB.
     The extracted data entry and decrypted JSON each have a 64 MiB limit.
   - Rust maps login, note, credit-card, and identity items.
   - Rust preserves supported vault, state, pin, TOTP, alternate URL/email, and custom-field metadata in encrypted item notes.
   - Aliases, attachments, and other unsupported types are skipped.
   - Only the Bitwarden and Proton Pass formats above support website
     passkey migration. Rust validates each discoverable ES256 (P-256)
     passkey and imports it as a separate encrypted vault item. Importing
     a website passkey leaves Nook’s device protection unchanged.
   - Proton Pass uses a version 1 MessagePack envelope. Rust decodes
     standard or URL-safe Base64 with or without padding.
     - The credential supplies the relying party when `rpId` is empty.
       The credential ID must match. Supplied relying party and user
       identifiers must agree with the decoded credential.
     - Rust accepts EC2 P-256 keys labelled `ES256`, `ESP256` or the
       legacy `Reserved` algorithm.
     - Missing or empty `kops` imposes no restriction. A nonempty list
       must include the assigned `Sign` operation. A verify-only key
       or a text label spelling “Sign” cannot authorize signing.
       Malformed lists, unknown assigned operations and duplicates
       cause a skip.
     - Rust ignores unrelated export and credential fields. It skips
       passkeys with unknown credential extensions or repeated
       `hmac_secret` fields. A missing or nil `hmac_secret` carries no
       PRF state. Nook skips credentials with stored PRF state because
       it cannot preserve that state.
   - Incomplete, malformed or unsupported passkeys count once each in
     `skippedUnsupported`. The `skippedPasskeys` count is a subset of
     that total. A skipped passkey leaves a valid login or supported
     TOTP data available for import. A passkey alone creates no empty login.
   - For Proton Pass, Rust counts skips by reason. The import report
     shows each count next to a localized explanation. Details use
     protocol names, format versions or translated phrases. The
     [import log](logging.md#failure-diagnostics) records the same counts.
     Neither surface includes raw parser messages.
   - Repeat imports match passkeys by relying party and credential ID.
     Matching credentials retain the highest signature counter and
     local labels. If the keys or user handles conflict for the same
     relying party and credential ID, Nook aborts the entire import
     before committing any changes. This applies both within the export
     and when a record conflicts with a passkey in the vault.
   - Provider-neutral reconciliation is computed in Rust with two HMAC-SHA-256 tags keyed by the active vault `secrets_key`:
     - an item-identity tag that excludes the password and provider metadata
     - a secret-version tag that includes the password or other secret value and is bound to that identity
   - For items other than passkeys, matching both tags adds missing notes
     and provider fields to the existing item. When only the identity
     matches, Nook keeps the different secret versions as separate items.
   - The event log requires both non-empty opaque tags beside every secret ciphertext.
   - Tags reveal equality only inside that vault.
   - Tags avoid repeatedly decrypting unrelated records.
   - Records with an older fingerprint scheme are decrypted and backfilled once.
   - Key-epoch rotation recomputes every tag with the new key.
   - WASM encrypts every accepted item and appends the import, enrichment, and fingerprint-backfill operations in one signed event.
   - The plaintext export is never persisted or logged by Nook.
9. **Authenticator items:**
   - Users can store Google Authenticator-compatible TOTP secrets as standalone
     secure items with a service, optional account label, and setup key or
     `otpauth://` URI. Manual keys use standard defaults; URI parameters are
     parsed by Rust without adding protocol controls to the ordinary form.
   - Rust parses Base32 setup keys and `otpauth://totp/...` URIs, validates the
     parameters, and derives the current code. Generated codes are ephemeral
     and are never added to the event log.
   - See [authenticator-items.md](../../../nook-platform/nook-core/.cortex/docs/spec/authenticator-items.md).
10. **Credit card items:**

- Users can store payment cards as standalone secure items with a title,
  optional cardholder name, card number, optional expiry, optional CVV, and
  notes. Numbers are Luhn-validated in Rust; list views expose only last
  four digits and never log full PAN or CVV.
- See [credit-card-items.md](../../../nook-platform/nook-core/.cortex/docs/spec/credit-card-items.md).

### C. Cryptographically Secure Password Generator

1. **Options Panel:** Located alongside the addition form.
2. **Parameters:**
   - **Length Slider:** Range 8–64 in UI (Rust accepts 8–128 via `PasswordGenerationOptions`).
   - **Character Sets:** Lowercase, uppercase, numbers, symbols.
3. **Generation:** Implemented in `nook-core` (`generate_password`) using `getrandom`. Rust owns the typed `PasswordGenerationOptions` contract and its secure defaults, and `nook-wasm` exposes both through typed free functions so generation never borrows the vault manager. UI only supplies control values, calls WASM, and populates the value field.

---

## 3. Database Schema & File Formats

### A. Ciphertext-backed session and encrypted search catalog

The WASM session holds encrypted per-record payloads. Full `SecretRecord`
plaintext exists only for an explicit reveal/copy/edit or while deriving a new
or changed catalog row, then it is zeroized.

IndexedDB `secret_search_v2:{store_id}:{bucket}` stores independently
age-encrypted and authenticated `SecretListItem` buckets. Searchable fields are
visible only in the unlocked WASM session; secret values and bodies remain
excluded. Buckets are assigned from opaque secret ids, so adding, changing, or
deleting an item rewrites one small bucket instead of the full 10,000-item
catalog. Unlock decrypts all cached buckets once, and later queries scan only
pre-normalized memory. Every successful vault open unconditionally deletes the
legacy plaintext `secret_search:{store_id}` key, even if the user never searches.
The catalog is local-only and is not uploaded to sync
providers.

### B. Local Projection Layout (YAML)

Path: browser-local `nook-projection.yaml` projection cache (IndexedDB `vault:{store_id}`).

```yaml
vault_version: 1
store_id: store_SMypl8K0w9Y
secrets:
  - id: secret_k9Qx2mNp4Rt
    type: api-key
    data: |
      -----BEGIN AGE ENCRYPTED FILE-----
      ...
      -----END AGE ENCRYPTED FILE-----
```

- **`store_id`:** Logical secret-store identity (`store_{token}`). Same value on every provider replica. See [secret-store-identity.md](../../../nook-platform/nook-core/.cortex/docs/architecture/secret-store-identity.md).
- **`vault_version`:** Local projection revision. Provider sync uses immutable event heads — see [vault-event-log.md](../../../nook-platform/nook-event-log/.cortex/docs/architecture/vault-event-log.md).
- **`id`:** Secret item id — generated items use `secret_{token}`; legacy human labels still load.
- **`data`:** Armored age ciphertext of the secret value only (YAML `|` block scalar for multiline armor).
- **Supported user-secret tags:** `login`, `api-key`, `seed-phrase`,
  `secure-note`, `passkey`, `authenticator`, `credit-card`,
  `file-attachment`, `person`, `address`, `identity-document`,
  `international-account`, and `domestic-account`. The last five and
  `credit-card` form the Personal data category; see
  [personal-data-items.md](../../../nook-platform/nook-core/.cortex/docs/spec/personal-data-items.md).
  A `passkey` plaintext payload is versioned and contains
  the RP/account metadata, credential id, user handle, ES256 PKCS#8/COSE key
  material, signature counter, discoverability, and backup flags. It is
  encrypted as one ordinary per-record payload; private key material never
  appears in projection YAML or event operations as plaintext. Creation and
  assertion run through the approved, unlocked extension device, not the
  generic add/edit form. A `credit-card` payload stores title, cardholder,
  normalized number, expiry, CVV, and notes; see
  [credit-card-items.md](../../../nook-platform/nook-core/.cortex/docs/spec/credit-card-items.md). A `file-attachment` payload
  stores title/file metadata plus standard-base64 file bytes (max 1 MiB
  decoded); list projections expose metadata only. See
  [file-attachments.md](../../../nook-platform/nook-core/.cortex/docs/spec/file-attachments.md).
  Example fixtures: `nook-app/nook-platform/nook-core/fixtures/` (generate via `cd nook-app/nook-platform && cargo run --example generate_vault_fixtures -p nook-core`).

### C. Local Storage Adapter (IndexedDB)

- **Database Name:** `nook_db`, version `1`, store `vault`
- **Records:**
  - `device_identity_wrapped` — versioned AES-256-GCM-wrapped hybrid age identity plus WebAuthn PRF or PIN metadata (never synced).
  - `device_identity_secret` — legacy plaintext record, deleted after successful passkey migration.
  - `device_id` — short fingerprint for UI.
  - `vault:{store_id}` — local projection cache for one vault.
  - Values are UTF-8 YAML text.

### D. GitHub Repository Adapter

- **Repository:** `{username}/nook` (auto-created if missing).
- **Event Path:** `meta-secret-nook/{identity_id}/{store_id}/events/{base64url_sha256_digest}.yaml`, in the folder of the identity that filed the vault
- **Endpoint:** `https://api.github.com/repos/{username}/nook/contents/meta-secret-nook/{identity_id}/{store_id}/events/{base64url_sha256_digest}.yaml`
- **Authentication:** `Authorization: Bearer {pat}`
- **Encoding:** Event content is pretty-printed UTF-8 YAML; GitHub API stores base64 in transit.
- **Concurrency:** Append-only `put_event_if_absent`; existing identical content is idempotent and different content at the same event id is corruption.

---

## 4. Cryptographic Specifications

- **Per-record encryption:** Each secret **value** is independently encrypted. Labels stay plaintext in the vault file.
- **Format:** Age ASCII armor (`age` crate with `armor` feature).
- **Session crypto:** `VaultCrypto` in `nook-core` derives scrypt identity/recipient once per connect and reuses them.
- **Work factor:** New encryptions use scrypt `N = 2^15` (`PROGRAMMATIC_SCRYPT_LOG_N`) because the vault key is high-entropy random hex, not a human passphrase. Existing records decrypt using the factor embedded in each age stanza.
- **Key generation:** 32-byte random DEC via `generate_dec()`; distributed per-device in vault `auth:` section.
- **Incremental save path:** WASM keeps `stored_armored: HashMap<key, armored_value>`. Saves serialize the cache to YAML without re-encrypting unchanged records.

### Vault access diagnostics

Nook exposes a Rust-owned diagnostic report for explaining encrypted vault
access without exposing plaintext secrets or key material. The report uses the
same `auth:` envelope parsing, device identity, and `secrets_key` decrypt path
as normal unlock, then returns only safe metadata:

- opaque, non-sensitive device/session identifiers and key-access status
  (`enrolled_decryptable`, `auth_row_missing`, `join_pending`,
  `device_identity_mismatch`, `envelope_decrypt_failed`,
  `unsupported_epoch`, or `corrupt_ciphertext`);
- auth key ids that have vault-key envelopes;
- per-secret decryptability status and explanation;
- current/known key epochs and event-payload epoch status when the event log is
  available.

Diagnostics never return `secrets_key`, `members_key`, private device identity,
passkey PRF output, password material, decrypted secret values, or identifiers
derived from private device identity or vault keys. Sync-provider credentials
remain outside the report because providers only replicate encrypted data; they
do not grant vault access.

---

## 5. Rust Domain Modules (`nook-core`)

- **`lib.rs` / `Database`**
  - **Responsibility:** Typed in-memory session, stored vault encrypt/decrypt
- **`vault_format.rs`**
  - **Responsibility:** YAML serialization and parsing
- **`vault_crypto.rs`**
  - **Responsibility:** Session-scoped age encrypt/decrypt
- **`validation.rs`**
  - **Responsibility:** Connect/secret validation, search filter
- **`password.rs`**
  - **Responsibility:** CSPRNG password generation
- **`passkey_authenticator.rs`**
  - **Responsibility:** RP/origin validation, ES256 registration/assertion, counters

All format, crypto, validation, and generator behavior must be covered by Rust tests (`task rust:test`). Integration workflows live in `nook-app/nook-platform/nook-core/tests/vault_workflow.rs`.

---

## 6. TypeScript / UI Boundaries

**Belongs in Rust (not TS/Svelte):**

- Vault serialization (YAML)
- Encrypt/decrypt
- Password generation
- Secret label/value validation
- Connect/PAT validation
- Secret search/filter
- WebAuthn request validation, key generation, signing, and counter mutation

**Belongs in UI only:**

- Tab navigation, loading spinners, toast messages
- `localStorage` for storage mode + PAT convenience
- Clipboard, reveal/hide, form bindings
- `requestAnimationFrame` yield before blocking WASM crypto (paint "Saving…")
