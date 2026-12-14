# Privacy Policy

**Last updated:** December 14, 2026

## 1. Introduction

Nook is an open-source, client-side password and secrets manager ([meta-secret/nook](https://github.com/meta-secret/nook)). This policy describes how the Nook **web application** handles information when you use it in your browser.

Nook is designed as a **zero-knowledge, local-first** vault. We do not operate a central Nook account service, and we do not receive or store your decrypted secrets on our servers.

## 2. Summary

- Your vault is **encrypted in your browser** before it is saved or synced.
- **Plaintext secrets exist only in your browser's memory** while the vault is unlocked.
- If you enable sync, your provider receives encrypted vault data and a signed keyring log.
- **We do not sell your data.** Nook does not include advertising or third-party analytics in the core open-source application described in this repository.

### What a backup reveals

Anyone who can read the backup, including your provider, can see the
keyring log. It contains dates, public keys, device labels, vault IDs,
published keyring names and sync destinations. Earlier labels can remain
in the log after you rename a device.

To help you recognize a backup before unlocking it, Nook can record the
site where the keyring log started or a vault was registered. This
includes the scheme, hostname and any nondefault port. The passkey
domain can also appear. These hints exclude page paths, credential IDs
and passkey cache contents. Nook encrypts the device type reported
when starting the log or registering a vault.

## 3. Information stored on your device

Nook stores the following information **locally in your browser** using
IndexedDB and related browser storage.

- **Vault and keyring** hold encrypted vault contents and the signed keyring log.
  Simple uses `nook_simple_generation_2`. When you approve an upgrade,
  Simple keeps the original copy in `nook_db` on the same site.
- **Device identity key** lets this browser participate in the vault.
- **Sync provider settings** (`nook_auth`) include the labels and credentials you save to sync encrypted replicas, such as a GitHub personal access token or Google OAuth access token.
- **Preferences** include your language and theme.
- **Session flags** track the vault’s locked state and interface preferences.

You can remove this data by clearing site data for Nook in your browser or uninstalling/clearing the browser profile. **If you clear local data without a sync provider replica, you may lose access to your vault.**

## 4. Information we do not collect

Nook (as open-source client software) **does not**:

- Create or manage a Nook user account on our servers
- Upload decrypted passwords, notes, seed phrases, or API keys to Nook-operated servers
- Host or recover your vault on your behalf
- Have access to your encryption keys in plaintext

If you self-host or deploy Nook, **you** control the hosting environment. This policy describes the application behavior, not your own infrastructure logs.

## 5. Google Drive (optional sync)

If you choose **Sign in with Google**, Nook uses Google Identity Services in the browser to obtain an **OAuth access token** with these scopes:

- `https://www.googleapis.com/auth/drive.file` — requested at sign-in. Nook opens or creates the `meta-secret-nook` folder in My Drive. It writes only app-created files there. To list backups, Nook reads file metadata and signed keyring logs in that folder.
- `https://www.googleapis.com/auth/drive.readonly` — requested only when the Nook folder is shared across Google accounts: when you authorize another account, or when a device joins with an onboarding link. Google authorizes `drive.file` per user, so an authorized account cannot otherwise read files created by another account. Until Google verifies Nook, Google shows an unverified-app warning for this step.

The Nook folder is **visible in your Google Drive**. Nook shares it only with the Google accounts you authorize. An authorized account can see the encrypted files of every vault in the folder, but cannot decrypt a vault without its key. Nook reads the folder's sharing permissions, including the email addresses of accounts with access, to show and manage authorized accounts.

- The OAuth token is stored **only in your browser** (like a saved GitHub token).
- Nook may read your **Google account email address** from Google's API to show "Signed in as …" in the UI.
- When you authorize an account, Nook sends the Google account email you enter to Google only to grant that account writer access to the Nook folder. Removing an account asks Google to revoke that access. Google may email the invited account about the shared folder.
- Google's handling of your account is governed by [Google's Privacy Policy](https://policies.google.com/privacy).
- Google Drive can read the backup information described in section 2. Your vault secrets stay encrypted.

You can revoke Nook's access anytime in your [Google Account permissions](https://myaccount.google.com/permissions).

## 6. GitHub (optional sync)

If you connect GitHub, you provide a **personal access token** and repository name. Nook stores the token **in your browser** and uses GitHub's API to sync encrypted vault data and signed keyring logs in a repository you control.

- GitHub's handling of your account is governed by [GitHub's Privacy Statement](https://docs.github.com/en/site-policy/privacy-policies/github-privacy-statement).
- GitHub can read the backup information described in section 2. Your vault secrets stay encrypted.

## 7. Multi-device and recovery passphrases

Nook supports **device enrollment** so other browsers can join your keyring, and optional **keyring recovery passphrases**: generated words that can add a new device to your keyring. Nook seals the keyring recovery key under those words with scrypt and syncs only that sealed copy; the words themselves never leave your device. Enrollment flows may use QR codes or links that carry **provider connection details**—you should share these, and your recovery words, only with devices and people you trust.

## 8. Security

Nook uses modern encryption for vault contents (including age-compatible secret encryption). **Lock vault** clears decrypted data from memory but leaves encrypted data and saved provider tokens on disk until you remove them.

Nook is **early-stage software**. Do not use it as your only copy of important credentials unless you also maintain independent backups (e.g. via sync providers you control).

## 9. Children's privacy

Nook is not directed at children under 13 (or the minimum age in your jurisdiction). We do not knowingly collect personal information from children.

## 10. Changes

We may update this policy as Nook evolves. The "Last updated" date will change when we do. Material changes should be reflected in the copy hosted at the URL registered in Google Cloud Console.

## 11. Open source

Nook's source code is available under the MIT License. Security researchers and users can inspect how data is handled in the repository.

## 12. Contact

For privacy questions about the Nook project:

- GitHub: [https://github.com/meta-secret/nook/issues](https://github.com/meta-secret/nook/issues)
- Project site: [https://nokey.sh](https://nokey.sh)
