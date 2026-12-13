# Secret Store Identity

## Overview

How Nook names and distinguishes **logical secret stores** (vault database files) from **storage providers** (where those files live).

**Related:** [auth-providers.md](../../../../.cortex/docs/architecture/auth-providers.md) §5,
[password-manager.md](../../../../../.cortex/docs/spec/password-manager.md) §3.

---

## 1. Problem

A user may connect several **storage providers** (local IndexedDB, GitHub repo A, GitHub repo B, Google Drive, …). Each provider holds immutable encrypted event files under `meta-secret-nook/{identity_id}/{store_id}/events/`.

Future work replicates **one logical database** across multiple providers. To do that safely we must answer:

- Is the file on provider A the **same** secret store as on provider B?
- Or are they **independent** vaults that happen to use the same app?

Provider credentials and file paths alone are not enough: the same user might point two GitHub repos at different vaults, or mirror one vault to local + cloud.

---

## 2. Prefixed on-disk ids

Nook uses **typed string prefixes** so ids are self-describing in YAML and logs:

- **`store_`**
  - **YAML field:** `store_id`
  - **Meaning:** Logical secret store (whole vault database)
  - **Example:** `store_SMypl8K0w9Y`
- **`secret_`**
  - **YAML field:** `secrets[].id`
  - **Meaning:** User secret item (generated ids)
  - **Example:** `secret_k9Qx2mNp4Rt`
- **`key_`**
  - **YAML field:** `auth[].pk_id`, `members[].pk_id`
  - **Meaning:** Device auth key (SHA-256 of the canonical hybrid age recipient string)
  - **Example:** `key_1f9ed892…2609439`

Random suffix tokens use `generate_id()` — 11 chars, base64url. Auth keys append the full 64-hex digest after `key_`.

Within the tagged V2 projection's `data`, `store_id` is a tagged
`VaultStoreIdentityVersions` value. For an assigned store it looks like
`{version: V1, data: store_SMypl8K0w9Y}`. See the
[secret row example](../../../../../.cortex/docs/spec/password-manager.md#b-local-projection-layout-yaml).

Require the prefix when parsing a store ID, user secret ID or auth key
ID. Never infer an ID from a human label or normalize bare tokens on
save. `SecretId::from_vault_record` preserves internal metadata keys
that follow their own record contract.

- **Secret store**
  - **Identifier:** `store_id`
  - **Scope:** One logical encrypted database
  - **Example:** `store_SMypl8K0w9Y`
- **Storage provider**
  - **Identifier:** `StorageProvider.id`
  - **Scope:** Saved connection in `nook_auth`
  - **Example:** compact id (no vault prefix)
- **Event log path**
  - **Identifier:** Provider config
  - **Scope:** Physical event location
  - **Example:** `meta-secret-nook/{identity_id}/{store_id}/events/{digest}.yaml` in `user/nook`

**Rules**

1. **Genesis:** `store_{token}` assigned on first persist (`generate_store_id()`). Sentinel assigns it only during atomic genesis after the complete participant roster is verified; a Sentinel genesis draft has no `store_id`.
2. **New secrets:** UI/WASM use `secret_{token}` via `generate_secret_id()`; e2e may still use human labels.
3. **Auth rows:** `pk_id` is always `key_{sha256_hex}` on write.
4. **Replication:** same `store_id` on every provider replica; mismatch → hard error. Replication is post-genesis storage and never creates Sentinel membership or unlock authority.
5. **Provider binding:** `StorageProvider.storeId` mirrors vault `store_id` after connect.

---

## 3. Multi-provider replication (one vault)

> **Architecture:** [unified-vault.md](../../../../.cortex/docs/architecture/unified-vault.md)
> owns local cache and sync replicas. [vault-session-and-lock.md](../../../../.cortex/docs/architecture/vault-session-and-lock.md)
> owns the vault and provider boundary.

```mermaid
flowchart LR
  subgraph store["Vault store_id: store_SMypl8K0w9Y"]
    E["meta-secret-nook/{identity_id}/{store_id}/events"]
  end
  E --> L[Local IndexedDB event store]
  E --> G[GitHub user/nook]
  E --> D[Google Drive meta-secret-nook root]
  E --> S[iCloud share]
```

Many **sync providers**, one **`store_id`** per active vault. Provider files are immutable event records; **`store_id` + causal event heads** drive reconciliation.

**Multiple vaults:** a user may have unrelated vaults (different `store_id`) on different providers or, in future, multiple caches in one browser. Replication never crosses `store_id` boundaries.

---

## 4. `key_{digest}` vs shortening `pk_id`

The **64-hex digest is kept** — only the **`key_` prefix** is added for type clarity. We do **not** shorten the digest to 11 chars:

- Digest is **deterministic** from the public key.
- Shortening would require `{ short_id → public_key }` lookup and rewriting all `auth:` / `members:` rows.
- **`AppId`** (16 hex) supplies the short UI fingerprint.

---

## 5. Implementation status

- **Prefixed `store_id` / `secret_` / `key_` in vault YAML**
  - **Status:** Implemented
- **`StorageProvider.storeId`**
  - **Status:** Implemented
- **Reject unprefixed store, user secret and auth key IDs**
  - **Status:** Implemented
- **Replication / mismatch guards**
  - **Status:** Implemented (`StoreIdMismatch` in `sync/vault_sync.rs`)
- **Event-log causal heads**
  - **Status:** Implemented

See the [identifier definitions](../../../../nook-auth2/src/ids.rs).
