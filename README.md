# Nook

<p align="center">
  <img src="nook-app/nook-web/nook-web-app/public/nook-cipher-rotor.png" alt="Nook logo" width="240">
</p>

<p align="center"><strong>Keys, not accounts.</strong></p>

<p align="center">
  <a href="https://nokey.sh">Site</a> ·
  <a href="https://simple.nokey.sh">Simple Vault</a> ·
  <a href="https://sentinel.nokey.sh">Sentinel Vault</a> ·
  <a href="https://github.com/meta-secret/nook">GitHub</a> ·
  <a href="LICENSE">MIT License</a>
</p>

Nook is a passwordless, local-first secrets manager.  Your vault is encrypted in
the browser, replicated only through storage you choose, and opened only by
keyrings you authorize.

Nook's k8s and k0s automation is Kubernetes-native: cluster Pods never run or control Docker, Podman, DinD, or another nested container runtime. BuildKit is build-only, and browser tests execute directly inside purpose-built Pods. The local-machine runtime policy remains intentionally undecided.

There is no centrally hosted Nook account and no master password. Your
browser can hold several independently protected local key stores. A signed
[keyring log](nook-app/nook-platform/nook-event-log/.cortex/docs/architecture/keyring-control-log.md)
keeps membership in sync across your devices.

> [!WARNING]
> Nook is early-stage software. Vault formats and workflows may still change.
> Do not use it as the only copy of important credentials or recovery phrases.

## Choose a vault

| Vault        | Best for                            | URL                                            |
| ------------ | ----------------------------------- | ---------------------------------------------- |
| **Simple**   | Everyday passwords and secrets      | [simple.nokey.sh](https://simple.nokey.sh)     |
| **Sentinel** | Quorum-protected high-value secrets | [sentinel.nokey.sh](https://sentinel.nokey.sh) |

They are independent applications and browser origins, not modes in one app.
The browser extension pairs only with Simple Vault.

After you pick a product, the first-device screen offers two intents: create a
new vault, or connect a sync provider for an existing compatible vault.

## Why Nook?

Most password managers give you one master password. You must remember it. It
can be phished. Lose it, and you may lose the vault.

Nook replaces that with device keys and deliberate consent:

- **Locally controlled.** Each local keyring owns a distinct protected app key.
  You decide which devices can join your keyring.
- **Ciphertext outside.** Secrets are encrypted before leaving the client.
  Providers carry data without owning access.
- **Consent required.** New devices and sensitive operations need visible,
  deliberate authorization. There is no account-reset service that can recover
  the vault for you.
- **Open machinery.** The code, protocols, and trade-offs are built in the open.

**Upgrading Simple Vault.** Open Simple in the browser profile and on
the site where you used v3.6.0. If Simple cannot verify the vault at
startup, it can still suggest a release that matches the storage format.
To upgrade an eligible vault, close tabs running earlier releases before
choosing **Create upgraded copy**.
Choose **Not now** to wait. Simple keeps the original. Local edits do
not transfer directly between copies. Both copies can still exchange
changes through a shared sync provider.

Use your original WebAuthn PRF passkey to unlock the upgraded copy.
The upgrade cannot recover missing credentials or convert a v3.6.0 PIN. Unknown vault
records [block migration](nook-app/.cortex/docs/spec/simple-vault-migration.md#keyring-and-provider-scope).

GitHub, Google Drive, iCloud, S3-compatible storage, and local-folder sync are
available today. Google Drive stores one folder per keyring under
`meta-secret-nook` in My Drive. Each vault has its own subfolder.
iCloud syncs through a share. You authorize other accounts on the folder
or share. A device invite names one authorized account and carries the
share target. Each browser signs in independently.

One trade-off: if you lose every approved device (and any recovery path you
configured), you lose the vault. Approve at least two devices.

## What you can store

| Type              | Fields                                                                                                                                                         |
| ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Login             | Website URL, username, password, optional notes                                                                                                                |
| API key           | Website URL, key, optional expiration date                                                                                                                     |
| BIP39 seed phrase | Account name, seed phrase                                                                                                                                      |
| Secure note       | Title, note (Markdown)                                                                                                                                         |
| Passkey           | Website/RP and account metadata; encrypted ES256 credential                                                                                                    |
| Authenticator     | Service, account, and TOTP setup key or `otpauth://` URI; browser extension can also enroll from a consented setup-page QR or visible setup key and attach reviewed backup codes |

Items are searchable through a browser-local encrypted catalog of list fields.
The catalog is decrypted into WASM memory only while the vault is unlocked.
Passwords, API keys, note bodies, seed phrases, full card numbers, OTP seeds,
passkey private keys, backup codes, and file contents are excluded. Secret
values stay masked until revealed. Authenticator items derive the current
one-time code locally in Rust/WASM and never persist generated codes. Nook also
includes a secure password generator.

Supported vault items can be edited in place. Replacement validation,
encryption, and persistence stay in Rust/WASM. Passkey private material remains
non-editable.

## Browser extension

Add Nook to Chrome or Brave for permissioned password filling, TOTP auto-fill,
and passkey use from an approved, unlocked Simple Vault.

The extension is a separately protected device. It pairs only with Simple
Vault; Sentinel never participates. Passkey generation, RP validation, signing,
and counter updates stay in Rust/WASM. On recognized one-time-code fields, the
user searches and chooses from all saved authenticator items in an
extension-owned 2FA picker, and the extension fills a freshly derived code.
Issuer and account labels never enter the website DOM. Setup-page QR and
setup-key enrollment and backup-code capture require the same explicit Pilot consent and
confirmation before anything is saved.

The extension keeps its own encrypted vault projection, pairing grants, and
sync-provider grants in extension-owned IndexedDB. Clearing website-local vault
data does not erase or revoke that independent extension device. Reopening the
same vault store reconnects it automatically; opening a different vault shows
the extension's current vault identity and requires an explicit, valid switch.

Production installs through the Chrome Web Store (Brave uses the same listing).
Development and PR previews offer an unsigned ZIP with Developer-mode install
instructions; see [Deployments](#deployments).

## Import from other managers

| Source                           | Format                                   | What imports                                  |
| -------------------------------- | ---------------------------------------- | --------------------------------------------- |
| Bitwarden                        | JSON (plaintext or password-protected)   | Logins, passkeys, secure notes, credit cards  |
| LastPass                         | Unencrypted generic CSV                  | Logins, secure notes                          |
| Keeper                           | Password-only KDBX 4 or plain CSV        | Logins, secure notes, TOTP from KDBX          |
| KeePassXC                        | Password-only KDBX 4 or plain CSV        | Logins, secure notes, TOTP                    |
| Dashlane                         | Unencrypted CSV or ZIP of CSV files      | Logins, secure notes, cards, identities, TOTP |
| 1Password                        | Unencrypted 1PUX                         | Logins, passwords, secure notes, credit cards |
| Apple Passwords                  | Unencrypted CSV                          | Website logins, TOTP                          |
| Chrome / Chromium / Brave / Edge | Unencrypted password CSV                 | Website logins                                |
| Proton Pass                      | Original ZIP, armored PGP or plain JSON  | Logins, passkeys, secure notes, credit cards  |
| Google Authenticator             | Migration QR codes (camera or images)    | TOTP accounts                                 |

Only Bitwarden and Proton Pass imports support website passkeys. Nook
imports complete, discoverable ES256 (P-256) passkeys as separate vault
items. Proton Pass entries that require HMAC or PRF support are skipped.
The import summary includes skipped passkeys in the unsupported total.
For Proton Pass, it also lists each reason and how many passkeys it affected.
A skipped passkey leaves the rest of a valid login available for import.
Keep access to your original manager until you’ve verified sign-in.

For an encrypted file, enter its export or database password in Nook.
Nook accepts both encrypted and plain ZIP exports from Proton Pass.
For Keeper or KeePassXC, use a KDBX 4.0 or 4.1 database that opens with
the password alone. Nook accepts files up to 64 KiB with gzip compression
or 16 MiB without compression. Key files and hardware keys are unsupported.
Nook also excludes account-restricted Bitwarden JSON, encrypted LastPass
files, Dashlane DASH backups and attachments.

Nook keeps different passwords for the same login as separate items.
If two passkeys for the same site share a credential ID but have different
keys or user handles, Nook stops the entire import before saving any changes.

## How it works

### Local-first vault

1. Open **Simple Vault** for everyday secrets or **Sentinel Vault** for a
   quorum safe. Sentinel member devices enter only through an owner-issued
   invitation.
2. Creating a **Simple** vault on the website protects this browser with a
   passkey by default. When creation starts from the unlocked extension, the
   extension's protected device identity creates the vault instead.
   **Sentinel** runs quorum / SLIP-0039 setup: the owner shares an invitation
   URL, each participant connects a protected device and returns a signed
   response, then the owner distributes encrypted shares and completes the
   first quorum unlock. Sync providers are optional and added later from
   inside the vault.
3. Secrets are encrypted in Rust/WASM before anything is written to storage.
4. The browser keeps an encrypted local copy. Sync providers are optional
   **replicas** of the same vault, not separate databases.

### Choosing how to unlock this device

A passkey with WebAuthn PRF is the default. When setting up a new local
key, you can choose a **device passphrase** where offered. Save the five words
Nook generates, hide them, then type them again in order to confirm.
Keep them separate from this device and from your keyring recovery words.

Someone who copies the protected key can try guesses offline. The word
PIN works only with that local key. Losing the browser profile can leave
you locked out even if you remember the words. Keep another approved
device or a separate recovery method. You cannot switch an existing
passkey to a PIN or use a PIN after a failed passkey prompt.

### When you come back

- After locking, use the same passkey or enter the same five words to unlock.
  The website and extension each have their own key and unlock separately.
- To recover from a backup, first choose the keyring that owns your vaults.
- Decrypted secrets exist only in the active browser session. Reveal and copy
  decrypt one item on demand, then free it when that action ends.
- Nook stores an encrypted search index in IndexedDB. While unlocked, it
  searches that index in memory without decrypting every item. **Lock vault**
  clears the in-memory index, vault keys and revealed values. The encrypted
  index, encrypted records and provider settings stay on this device.

### Recognizing a backup

Before you unlock a keyring, check when and where its log started.
A vault may have joined that keyring on a different site. Look for the
listed passkey domain in your passkey manager. For example, the site
`https://localhost:5173` can use a passkey for `localhost`.
A current backup can explicitly mark the site as `Unrecorded`. Nook
never guesses missing hints. It rejects older, untagged keyring events.

Anyone who can read the backup can see those hints and the device labels
in the signed log. The backup picker shows the member list only after
you prove access. Nook encrypts the creator’s device type when available.
It cannot list the passkeys stored on other devices.

### Devices & access

Unlock your keyring and open **Overview** to check which installation
started the log. Select a vault on the keyring card to see which app
registered it. Nook shows these details when available.

**Devices** lists the apps that belong to the keyring now.
**Keys** shows what Nook knows about the passkey protecting this
browser. You can manage a keyring even before it has any vaults. See
[Devices and access](nook-app/.cortex/docs/spec/devices-and-access.md).

### When you add another device

1. On an enrolled device, choose **Add my device** for Google Drive.
   Nook saves an encrypted invitation in the top level of your My Drive,
   outside the shared Nook folder. Keep the invite code handy.
   To show a QR code or join link, choose **Other ways to connect**.

2. On the new device, choose **Connect another device** and sign in to
   the same Google account. Protect the device with a passkey and enter
   the passphrase within 24 hours. The invitation works once, without
   another approval.

To invite another Google account, choose **Share with someone**.
Check the email address before confirming. The account gets write
access to the entire Nook folder, including other keyrings’ encrypted
files. Redeeming the invitation grants access to every Simple vault
in the selected keyring. Send the passphrase separately from the link.

If this browser’s passkey already protects another keyring, Nook keeps
that keyring intact. Use another browser profile to join with the invite.

If you find the keyring through a sync provider, you can also request to
join. An enrolled device must approve that request.

### Current shipped architecture layers

| Layer                  | What it does                                                                                                                                     |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| Local key store        | Each local keyring has a protected hybrid age key (ML-KEM-768 + X25519) that seals its Ed25519 signing seed. Only unlocked sessions hold plaintext. |
| Keyring directory      | Records local keyrings, the selected keyring, public app-key membership, and locally known vault grants.                                             |
| Key envelopes          | Vault keys are wrapped per authorized app key so approved installations unlock secrets without a central authority.                                    |
| Sync transport         | Optional providers move encrypted vault events; app-ID-scoped credentials cannot cross a keyring transition.                                          |
| Event log              | Content-addressed, signed events form a causal DAG so replicas converge without a central sequencer.                                                     |

The shipped browser stores a local keyring directory, selected keyring, and
`local_identity_keyring_v1`. It opens the signing seed from the protected
local key store. A standalone seed cannot restore access.
Local encrypted keyring-to-vault grants are implemented for Simple vaults.
Sentinel vaults still require their own quorum ceremony.

```text
local command
  → signed encrypted event
  → IndexedDB event store
  ↔ set union ↔ GitHub (meta-secret-nook/…)
  → causal DAG + deterministic projection
  → encrypted session + encrypted local search catalog
  → one-record plaintext exposure on reveal/copy (unlocked only)
```

Cryptography and domain logic run in Rust compiled to WebAssembly. Secret
payloads are typed YAML encrypted with [age](https://age-encryption.org/).

## Architecture

App code lives under `nook-app/`. Dependencies flow one way:

```text
nook-vault-simple / nook-vault-sentinel / nook-web-extension
  ├─> nook-wasm              browser I/O + full vault session bridge
  │    ├─> nook-core         vault application services, secrets, sync policy
  │    │    ├─> nook-authenticator-domain
  │    │    ├─> nook-event-log
  │    │    │    ├─> nook-auth2
  │    │    │    └─> nook-replication
  │    │    ├─> nook-i18n
  │    │    └─> nook-app-common
  │    └─> nook-companion-core
  │         ├─> nook-authenticator-domain
  │         ├─> nook-i18n
  │         └─> nook-event-log
  └─> nook-companion-wasm   size-sensitive extension policy bridge
       └─> nook-companion-core

nook-auth2 ─┬─> nook-authenticator-domain
            ├─> nook-i18n
            └─> nook-app-common
```

`nook-app-common` is a leaf dependency used directly by both `nook-auth2` and
`nook-core`; it does not sit between the event-log and replication layers.

| Package                     | Role                                                                                                                                                              |
| --------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `nook-app-common`           | Versioned persisted-type declarations and descriptors |
| `nook-i18n`                 | Shared localization API, bundle assembly and runtime translation for feature-owned catalogs |
| `nook-authenticator-domain` | Dependency-light closed values for passkey protection, TOTP metadata, and backup-code update policy shared across authentication, vault, and extension boundaries |
| `nook-auth2`                | Portable keyring and key access: keyring directories, local key stores, app keys, age envelopes, and recovery helpers                                  |
| `nook-replication`          | Portable replication: causal DAG indexing, append-only replica sets, outbox and repair planning                                                                   |
| `nook-event-log`            | Portable vault history: canonical signed events, actor authorization, deterministic projection, key epochs                                                        |
| `nook-core`                 | Vault application domain: typed plaintext secrets, encryption workflows, provider-neutral sync and session policy                                                 |
| `nook-companion-core`       | Portable extension policy for authentication workflows, pairing grants, and host and field classification                                                         |
| `nook-companion-wasm`       | Small `wasm-bindgen` bridge exposing companion policy to extension contexts                                                                                       |
| `nook-wasm`                 | Full `wasm-bindgen` bridge, IndexedDB keyring/provider persistence, remote-provider I/O, and keyring-scoped session manager                                      |
| `nook-vault-simple`         | Independent Svelte 5 Simple Vault application                                                                                                                     |
| `nook-vault-sentinel`       | Independent Svelte 5 Sentinel Vault application                                                                                                                   |
| `nook-web-app`              | Public site and unified local e2e harness                                                                                                                         |
| `nook-web-extension`        | Simple-only Manifest V3 companion (Nook Pilot: login HUD, credential fill, takeover)                                                                              |
| `nook-web-shared`           | Presentation/browser glue safe to share between vault apps                                                                                                        |

Inside `nook-web-shared/src/vault-app/lib`, browser-owned modules are grouped by
capability (`app`, `auth`, `content`, `enrollment`, `extension`, `runtime`, and
`vault`). Provider-specific authentication adapters live under `auth/google`
and `auth/icloud`; portable provider policy remains in Rust.

Deeper documentation lives in [`.cortex/`](.cortex):

- [Architecture](.cortex/shared/architecture/system.md)
- [Vault event log](nook-app/nook-platform/nook-event-log/.cortex/docs/architecture/vault-event-log.md)
- [Unified vault / local-first](nook-app/nook-platform/.cortex/docs/architecture/unified-vault.md)
- [Vault session and lock](nook-app/nook-platform/.cortex/docs/architecture/vault-session-and-lock.md)
- [Password manager](nook-app/.cortex/docs/spec/password-manager.md)
- [Decentralized multi-device auth](nook-app/nook-platform/nook-auth2/.cortex/docs/spec/decentralized-auth.md)
- [Engineering principles](.cortex/teams/ai/docs/architecture/core-beliefs.md)
- [Agent map](.cortex/AGENTS.md)

Development issues are stored in the versioned
[Nook Workbench](https://github.com/meta-secret/nook-workbench) instead of this
repository's GitHub Issues or source tree. Agent plans, worklogs, and build
statistics are not published there.

## Deployments

| Channel       | Site                                                        | Simple                                                                                              | Sentinel                                               |
| ------------- | ----------------------------------------------------------- | --------------------------------------------------------------------------------------------------- | ------------------------------------------------------ |
| Production    | [nokey.sh](https://nokey.sh)                                | [simple.nokey.sh](https://simple.nokey.sh) · [simple.meta-secret.io](https://simple.meta-secret.io) | [sentinel.nokey.sh](https://sentinel.nokey.sh)         |
| Main (dev)    | [dev.nokey.sh](https://dev.nokey.sh)                        | [simple.dev.nokey.sh](https://simple.dev.nokey.sh)                                                  | [sentinel.dev.nokey.sh](https://sentinel.dev.nokey.sh) |
| Pull requests | Cloudflare `pr-<number>.<project>.pages.dev` branch aliases | matching Simple alias                                                                               | matching Sentinel alias                                |

`simple.meta-secret.io` serves the same Simple vault for organizations that block
`.sh` domains. It is a separate browser origin from `simple.nokey.sh` with its own
storage and passkeys. A browser extension build pairs with one Simple vault; the
production release publishes one package for each. The alias package has its
own extension identity and ships from `simple.meta-secret.io/downloads/`
(`task extension:build VAULT=meta-secret` builds it).

Open **Releases** in the Simple header to see which build is running and choose a
retained version. The initial list shows the v3.0.1 baseline, releases that
introduced a vault migration, and the latest release. Open **All versions**
to search the full archive when there are additional releases. On a preview, the screen identifies
the running preview separately from the available archives. Pinned builds use
the same origin for passkey unlock and local storage.

Select **Check this device** to find a release that matches your local
copy. **Open in Nook** names the matching version. If an upgrade is
available, **Review migration** lets you check it before you decide.
The check never unlocks or changes your vault.
See [Simple Vault release compatibility](nook-app/.cortex/docs/spec/simple-vault-migration.md).

Each PR site and `dev.nokey.sh` publish a browser-extension ZIP under
`/downloads/`. Immutable production releases publish the versioned ZIP at
`nokey.sh` and on the GitHub Release. Production installs go through the Chrome
Web Store; the ZIP remains a verifiable release artifact.

## Run locally

Prerequisites:

- Docker with Buildx
- [Task](https://taskfile.dev/)
- [Bun 1.3.14](https://bun.sh/) for host-run Loom commands

The root `Taskfile.yml` is the repository entrypoint. Compile, test, and
package installs run inside the project container. Infrastructure commands use
[`infra/Taskfile.yml`](infra/Taskfile.yml) as their composition root and flatten
domain-owned modules from [`infra/tasks/`](infra/tasks) into the public
`infra:*` command surface; standalone infrastructure shell scripts and orphan
domain Taskfiles are prohibited.

Repository automation has one hard language boundary: do not add Python source,
runtime invocations, packages, or inline programs. Use Bun/TypeScript for
scripts and controllers, Rust for compiled behavior, and Taskfiles for
orchestration. `task preflight:source-architecture` uses one filesystem
inventory and reads only automation-capable files for runtime references.

Project skill semantics live only in team-owned Markdown under `.cortex` and
are indexed through the AI dynamic-skill catalog. Harness-specific profiles
must remain outside the tracked repository. Use `task loom:cortex-audit` to
verify canonical links, catalog coverage, and the absence of tracked harness
skill mirrors.

Deterministic implementations of those semantics are ordinary Bun and
TypeScript packages co-located under the owning skill's `scripts/` directory.
They share the pinned `.cortex` Bun workspace and its hoisted dependency tree.
They are code, not skill-card mirrors. Use `task skills:install` and
`task skills:verify` for the executable-skill workspace gate.
`task loom:verify` additionally applies the repository AST capability and
exact-consumer boundary. The Cortex article application is currently consumed
in-process by Loom. Agents can discover and invoke its static action through
`task skills:tools-list` and one inline-YAML `task skills:run` request.

```sh
task web:dev
```

The first run builds a pinned `mkcert` utility container, writes TLS material
under `~/.nook/https/` (shared across git worktrees), and asks the host OS to
trust that local CA. Leftover checkout-scoped `.nook/https/` material is copied
once into the home directory before a new CA is minted.
Open [https://localhost:5173](https://localhost:5173) for the landing page, or
[https://localhost:5173/app/](https://localhost:5173/app/) for the unified
local test harness. Production builds are `bun run build` inside
`nook-vault-simple` and `nook-vault-sentinel`; they never use a hostname flag
to select a vault type.

All web surfaces consume one audited `nook-wasm` package compiled once. Each
entrypoint configures its immutable Rust-owned application identity before
loading app modules, so Simple and Sentinel remain separate projects and
origins without recompiling the same Rust library per surface.

`setup` runs automatically before docker tasks and rebuilds the `nook-web:local`
image so it reflects current source. Buildx prepares the Rust/WASM and web
dependency branches in parallel, exports generated WASM and coverage through a
commit-scoped host directory, then builds a web-only image. Concurrent builds
cannot consume each other's handoff; Rust `target/` and the compiler toolchain
never enter `nook-web:local`.

Rust compilation can use authenticated SeaweedFS S3 sccache deployed from
[`infra/`](infra) at `https://sccache.dev.nokey.sh`. Authorized local and
trusted Main builds write `nook-sccache`; manually dispatched Remote tasks
use a separately authorized read-only identity for that bucket. Branch builds
reuse trusted compiler objects but cannot replace them.
Run `task infra:sccache:credential:sync` and
`task infra:registry:credential:sync` once to create mode-`0600` credentials in
`~/.nook/cache/` (shared across checkouts; never written into the repo). Registry
sync also runs `docker login registry.dev.nokey.sh`. Local Rust builds require
those S3 key files (`task sccache:ensure` fails closed without them). Secret-free
hosted jobs set `SCCACHE_OPTIONAL=1` and compile without sccache. Trusted Main
receives the read/write bucket identity; explicit Remote tasks receive the
read-only identity. Pull-request, arbitrary-ref, dependency-update, and
AI-authored jobs receive neither. Stable BuildKit secret IDs keep credential
values out of layer cache keys. Override the endpoint with `SCCACHE_ENDPOINT`.
Runtime containers receive an explicit 1,048,576 open-file limit; override it
with `DOCKER_NOFILE_LIMIT`.

macOS has no inotify; Docker workloads use the inotify implementation in Docker
Desktop's Linux VM. Reapply after Docker Desktop restarts:

```sh
docker run --rm --privileged --pid=host registry.dev.nokey.sh/library/busybox:1.37.0 \
  sysctl -w \
  fs.inotify.max_user_instances=2500 \
  fs.inotify.max_user_watches=10485760
```

On Linux development hosts, raise and persist the same kernel-wide limits:

```sh
sudo sysctl -w fs.inotify.max_user_instances=2500
sudo sysctl -w fs.inotify.max_user_watches=10485760
printf '%s\n' \
  'fs.inotify.max_user_instances=2500' \
  'fs.inotify.max_user_watches=10485760' \
  | sudo tee /etc/sysctl.d/99-nook-docker.conf
sudo sysctl --system
```

To raise macOS file-descriptor ceilings by 10×:

```sh
sudo sysctl -w kern.maxfiles=2764800
sudo sysctl -w kern.maxfilesperproc=1382400
sudo launchctl limit maxfiles 1382400 2764800
```

The launchd limit applies to newly launched processes — reopen affected
terminals afterward.

To use GitHub sync, connect a personal access token in the UI. Nook stores
the signed keyring log and encrypted vault data under `meta-secret-nook/`
in a private repository.

## Development

Delivery uses one Gizmo context and five Cortex engineering team domains:

- [Gizmo Prime](.cortex/docs/spec/index.md) owns coordination, integration,
  lifecycle state, and the final integrated PR verdict.

- [AI](.cortex/teams/ai/index.md) owns Cortex, Loom, agent skills,
  expert routing, self-improvement, and deterministic AI automation.

- [Development core](.cortex/teams/dev-core/index.md) owns portable Rust,
  Rust/WASM domain contracts, security logic, and core product specifications.
- [Security](.cortex/teams/security/index.md) owns security
  architecture, cryptographic policy, trust boundaries, and security
  acceptance.
- [SRE](.cortex/teams/sre/index.md) owns CI/CD, runners, containers, k0s,
  Kubernetes, deployments, and provider operations.
- [Web development](.cortex/teams/web-dev/index.md) owns browser apps,
  extension presentation, Svelte/TypeScript interaction behavior, browser
  evidence, and repository-wide TypeScript/Svelte engineering practices.

The [root Cortex graph](.cortex/index.md) routes delivery control to
Gizmo and implementation to one functional team owner. That owner may request
a bounded unit from another implementation team as an expertise provider.
Gizmo is never an expertise provider. Each worker loads only its own team graph
and the explicit expertise contract. [Shared knowledge](.cortex/shared/index.md)
is loaded only for a named cross-team dependency. It is not an implementation
team.

Ordinary implementation agents return verified worker branches to Gizmo. The
upstream integration agent integrates them into the feature branch, and the
Feature Gizmo authorizes Delivery Pipeline to publish it and request the hosted
**`build:compile`** task through **`task remote TASK_NAME=build:compile`**.
Feature-stage execution is build-only. Full tests, coverage, preflight, e2e,
and complete PR validation belong to the feature pull-request lifecycle. The
Feature Gizmo authorizes PR Lifecycle Agent to publish ongoing work as a
draft. Marking a product PR ready for review runs the full web and extension
E2E suites. They also run when a product PR opens ready and on every later
push while ready. Use `ci:full-e2e` for early feedback on a draft.
Documentation-only PRs receive the lighter policy checks. See the
[pre-merge scope rules](.cortex/teams/sre/workflows/ci-pipeline.md#browser-validation-before-merge).

Project-scoped module experts use stable semantic role names defined by the
[Cortex registry](.cortex/teams/ai/docs/architecture/module-experts.md). Universal
worker behavior follows the [root Cortex contract](.cortex/AGENTS.md). The
typed Loom catalog mirrors their roles and bounded read-only context.
Run **`task loom:module-experts:validate`** to verify complete production-module
routing, generated WASM binding contracts, the
`internal_api_expert` boundary, and research exclusions. Gizmo selects and
invokes module experts through the active harness; Loom does not own an expert
journal, replay, or completion-handoff path.

Structural refactoring uses a separate read-only expert registry so overlapping
maintenance scopes do not pretend to own production modules. Run
**`task loom:structural-experts:validate`** to verify the exact code, Cortex,
and synthesis role contracts. Gizmo invokes these roles through the active
harness. Every role remains nondelegating and read-only. See the
[structural refactoring registry](.cortex/teams/ai/docs/architecture/refactoring-experts.md)
and [workflow](.cortex/teams/ai/workflows/structural-refactoring.md).

```sh
task loom:cortex-session-clean # assert temporary agent memory is removed
task loom:module-experts:validate # named read-only expert and production-module routing audit
task loom:structural-experts:validate # exact structural role and bounded-scope audit
task remote TASK_NAME=rust:ci # BuildKit-native Rust lane on ARC when enabled
task remote TASK_NAME=preflight # repository invariant checks on exact pushed HEAD
task remote TASK_NAME=web:build # direct-Pod web build
task remote TASK_NAME=web:e2e # direct-Pod browser proof
task remote TASK_NAME=extension:e2e # direct-Pod extension browser proof
task pr:validate PR=410    # complete exact-head validation without Codex review
task pr:validate PR=410 FULL_E2E=1 # final Main-fix gate
task check                 # format, lint, tests, coverage floor, builds (optional local / CI mirror)
task preflight             # fast Rust checks for whole-repository invariants
task build                 # Rust, WASM, web, and extension production build
task web:dev               # trusted-HTTPS local Vite development server
task web:test              # web unit tests
task web:test:e2e:pr       # fast Playwright subset (IndexedDB / local provider)
task web:test:e2e:isolation # Simple/Sentinel project and origin boundary suite
task web:test:e2e          # full local-provider Playwright suite (no PAT)
task web:test:e2e:sync-live  # live GitHub sync e2e (requires NOOK_GITHUB_PAT)
task extension:build       # browser extension package (VAULT=nokey|meta-secret|localhost|<Simple vault URL>)
task extension:check:fast  # host-cached extension format/unit/manifest/security gate
task extension:build:localhost # local-only identity targeting trusted HTTPS localhost
task extension:install:hosted PR=410 # verify and install an isolated hosted PR build
task extension:smoke:hosted CHANNEL=dev # disposable Chromium hosted extension + Simple Vault smoke
task extension:setup:brave CHANNEL=dev # Brave setup with interactive passkey prompts
task extension:run:chrome CHANNEL=dev # Chrome for Testing auto-loads; branded Chrome opens one-time setup
task extension:run:brave CHANNEL=prod # launch a hosted build in an isolated Brave profile (no vault setup)
task extension:dev         # host-native Brave loop: Vite, the local S3 server, extension rebuilds
task s3:dev                # pinned local S3 server (SeaweedFS) on http://127.0.0.1:8333 with test-only keys
task s3:dev:reset          # delete the local S3 server's dev data (refuses while it runs)
task ci:pr                 # optional local mirror of the non-browser PR gate (daemon BuildKit; never shared nook-pr)
task ci:pr:e2e             # explicit full web + extension e2e validation (optional)
task pr:preflight PR=410   # JSON audit: base, policy, exact-head runs/deployments, feedback
task pr:review PR=410      # optional circuit-guarded exact-head Codex review request
task pr:review:stabilize PR=410 # one bounded feedback snapshot after validation dispatch
task docker:coverage:export  # coverage-only CI fallback (no app image export)
task sccache:stats          # shared SeaweedFS S3 compiler-cache object presence
task infra:deploy           # deploy SeaweedFS/registry plus k0s, Kata, and ARC
task infra:ovh:server:deploy INFRA_OVH_SERVER=nook-rise-s-2 # install/reconcile a declared OVH worker and join k0s/ARC
task infra:ssh:home:configure # install and prove pinned browserless LAN SSH for the home worker
task infra:ssh:home:status # verify the home worker remains reachable without interactive authentication
task infra:arc:deploy       # deploy ARC plus one persistent BuildKit shard per build node
task infra:arc:activate     # route opted-in trusted Rust and remote jobs to ARC
task infra:arc:fallback     # route opted-in Rust and remote jobs to GitHub-hosted capacity
task infra:kubernetes-cache:prove # prove production-derived Zot and BuildKit behavior on ephemeral k3d
task infra:kubernetes:console:install # install kubectl, Helm, k9s, and SSH-user access
task infra:kubernetes:tools:status  # verify the remote operator console
task infra:k0s:status       # inspect the remote cluster and workloads
task infra:k0s:diagnose     # bounded k0s, CNI, firewall, and control-plane evidence
task infra:k0s:network:refresh # recreate egress-capable Pods after a CNI migration
task infra:kata:verify      # prove a Pod is using the Kata guest kernel
task infra:kata:diagnose    # bounded Kata installer and runtime evidence
task infra:services:diagnose # bounded Docker and Compose network evidence
task infra:services:repair-network # recover Docker 26 chains without daemon restart
task infra:status           # inspect the remote infrastructure stack
task infra:sccache:check    # remote SeaweedFS S3 anonymous-deny + signed access
```

Expensive remote browser/full-suite dispatches and the initial
`task pr:validate` request refresh the target base first and stop immediately
when the branch is behind. Merge the reported `origin/<base>` into the delivery
branch before spending hosted validation.

Labeled PR validation and merged-head verification run the shared **Rust
ecosystem** gates through `pr.yml` and `main.yml`. Each lifecycle therefore
shows product and ecosystem checks on one Actions run.
`task docker:ecosystem:*` runs dependency policy (per-workspace Taskfile
checks in the cache-only `rust-ecosystem-dependency-policy` BuildKit target), RustSec,
Proptest/Insta/Loom, cargo-fuzz, and Dylint from sibling Dockerfiles under
`nook-app/nook-platform/docker/rust/` as separate images off `rust-base`
(`rust-ecosystem-policy-tools`, `rust-ecosystem-nightly`) so the product base
stays lean. Kani runs through its Dockerized Task target. Also covered:
generated and snapshot tests (Proptest and Insta),
bounded concurrency exploration (Loom), parser fuzzing (`cargo-fuzz`), model
checking (Kani), and repository-selected Rust lints (Dylint). Fast
deterministic tests remain part of ordinary Rust testing. Fuzz, Loom, Kani, and
compiler-coupled Dylint checks have bounded hosted jobs. Main also covers
minds-only and mixed pushes while skipping product jobs for minds-only changes.
Schedule, manual, and labeled minds-only PR entry points stay in thin
`rust-ecosystem.yml`. The selection and configuration policy lives in
[`.cortex/teams/sre/workflows/quality.md`](.cortex/teams/sre/workflows/quality.md).

See [`infra/k0s/README.md`](infra/k0s/README.md) for the failed Main-repair
inspection and recovery workflow.

PR browser suites run directly in the validation runner; no PR-specific
browser image is published.

Live sync e2e reads `NOOK_GITHUB_PAT` from the environment or
`nook-app/nook-web/nook-web-app/.env.test.local`; see
`.env.test.example` next to that file.

Architecture changes belong in the lowest appropriate layer: shared
dependency-light application primitives in `nook-app-common`, key access in
`nook-auth2`, provider-neutral causal replication mechanics in
`nook-replication`, signed vault history and projection in `nook-event-log`,
vault application services in `nook-core`, browser I/O in `nook-wasm`, and UI
in `nook-web-*`. When package boundaries, sync model, or public Task commands
change, update this README in the same change (see
[`.cortex/AGENTS.md`](.cortex/AGENTS.md)).

### Docker dependency caches

Docker builds use [cargo-chef](https://github.com/LukeMathWalker/cargo-chef)
and independent **linux/amd64** Rust, web dependency, and browser lineages.
Trusted PR validation uses one ordinary ARC job Pod on `nook-k0s-container`.
All steps use one checkout and the persistent rootless BuildKit shard on that
Pod's node. Rust and web solves run in BuildKit; Playwright runs directly in the
job Pod. The hook supplies a Docker CLI only: no daemon, runtime socket, DinD,
host path, or privileged job container. The runner uses a pinned infrastructure
Debian browser image, not an image published for each Nook PR.

The one-job phases are `ci:pr:verification`, `ci:pr:tests`, then the joined
`ci:pr:post-tests` barrier. The test phase keeps Docker-side coverage
generation and per-package floor enforcement in BuildKit; the post-test
barrier runs heavy checks and browser-artifact preparation concurrently before
optional browser suites.
Verification includes formatting, Loom/tooling checks, Clippy, TypeScript
checks/lint and product builds before expensive test compilation. Independent
work runs concurrently within each phase. Preview publication stays in the
same job; PR coverage artifacts and comments are no longer transported or
reported.
The phase definitions live in `nook-app/ci/pr.yml` and
`nook-app/ci/pr.docker-bake.hcl`; coverage/preview use composite actions,
not reusable workflows that allocate additional runners.

PRs do not import/export registry layer caches or publish intermediate Nook
images. Local outputs contain browser/deployment files only; coverage remains
inside the Docker/BuildKit solve and is enforced there.
Later PRs can land on another node: warm cross-run locality is not guaranteed.
Main, release and explicit remote workflows retain their existing portable Zot
cache/image contracts. The node-local Service prevents cross-node BuildKit
traffic, and sccache remains the shared compiler-object cache.

`task infra:arc:deploy` temporarily quarantines every declared build node from
new ARC scheduling while it converges host prerequisites. It persists
`kernel.keys.maxkeys=20000` and `kernel.keys.maxbytes=2000000` in
`/etc/sysctl.d/91-nook-buildkit-keyring.conf`, applies them at runtime, and
verifies every host before reactivating any node. Operators need passwordless
sudo for `sysctl`, `install`, and the existing k0s administration commands.

Fork and Dependabot PRs use secret-free GitHub-hosted containers and a hosted
builder. Trusted PRs keep the full sccache credential tuple, telemetry and
zero-hit health gate. No cluster infrastructure or registry ACLs are changed
by the workflow itself.

`task infra:bake-cache:prove-pr` is the Docker-backed PR simulator proof.
It creates a disposable builder and runs real cold/warm verification, test and
heavy solves without Zot, checks their outputs and verifies failure barriers.
Logs and BuildKit metadata remain in the printed temporary output directory.
The existing `task infra:bake-cache:prove` runs this local-cache proof before
its registry-portability scenarios. No custom cache-validity model is used.

Before enabling the new PR path, publish the source-free runner through the
trusted remote ARC workflow with `task remote TASK_NAME=ci:pr:runner:publish`.
The workflow uses package-write only for this publication; PR jobs receive
package-read and authenticate the job container with their scoped token. Then set the repository variable
`NOOK_PR_RUNNER_IMAGE` to its immutable `ghcr.io/...@sha256:...` digest.
This image uses the same Debian Trixie ABI as the exported preflight reporter,
with system Chromium, ffmpeg, Xvfb, Bun, Node, Task and the pinned SeaweedFS
`weed` binary (the local S3 server Playwright starts), but no product source.
It is rebuilt only when the runtime tooling changes.
Deploy the updated ARC container hook and
BuildKit ingress policy. Job containers need the injected Docker client and
node-local BuildKit access. The strict rule for `main` requires the GitHub Actions check
`PR validation / Merge readiness` to pass on a branch up to date with
`main`. Drafts report `PR validation / Draft verification and preview`.

`task infra:kubernetes-cache:prove` is the local portable Kubernetes integration
proof. It creates three k3d agents and patches the production Zot, rootless
BuildKit, and NetworkPolicy resources. Docker creates only the k3d
infrastructure containers.
Kubernetes workloads receive no runtime socket, service-account token, host
path, or privileged context. The proof covers cache persistence and
cross-shard portability. Clients run on their selected shard's node through the
production node-local Service. The proof does
not replace production evidence for k0s, node-local Service routing, WireGuard,
Kata, ARC lifecycle, capacity, or performance. CI checks the static proof
contracts but does not run k3d.

Workspace source is copied into the slim `nook-web:local` image (sealed image;
no runtime bind mount except `task web:dev`). Explicit `task rust:*` and
`task wasm:*` commands load a separate source-sealed Rust image on demand.

Rust compilation has a second cache boundary below Docker layers: pinned
`sccache` clients use authenticated SeaweedFS S3 to reuse compatible
source-sensitive compiler outputs whenever credentials are available.
Same-repository Main, PR, Rust ecosystem, and Remote jobs mount those
credentials; fork/release/secret-free builds bypass sccache. SeaweedFS does not
cache Cargo downloads or Docker layers. Portable native test reuse preserves
[combined coverage enforcement](.cortex/teams/sre/docs/architecture/engineering-harness.md#native-rust-source-and-test-reuse).
PR CI enforces package coverage floors inside the Docker/BuildKit solve and
does not upload or comment on a redundant coverage report. The old exact-input
artifact-promotion and Main-baseline comparison workflows are removed:
Docker/BuildKit owns reuse of unchanged verification layers.
No new performance budget is claimed until cold/warm measurements are run.

After changing Rust dependencies, commit the updated lockfile:

```sh
cd nook-app/nook-platform && cargo generate-lockfile
git add nook-app/nook-platform/Cargo.lock
```

## License

Nook is available under the [MIT License](LICENSE).

The encrypted Proton Pass importer uses [OpenPGP.js](https://openpgpjs.org/),
licensed under the [GNU LGPL version 3 or later](https://github.com/openpgpjs/openpgpjs/blob/v6.3.3/LICENSE).
