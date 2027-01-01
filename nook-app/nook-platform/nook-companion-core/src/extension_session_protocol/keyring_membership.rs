//! Session requests through which the browser extension is an app of its
//! keyrings: the web app adds it with its own key and hands it the keyring's
//! log and each vault's records; it joins from that log, opens the vaults,
//! pairs vaults created later, and connects further keyrings, each with its
//! own app key.

#![allow(dead_code)] // Serde reads the private wire fields during concrete decoding.

use super::queue::QueueDisposition;
use super::request::ExtensionEventLogRecord;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

/// Join the keyring the web app just added this app to, from the keyring's
/// control log it handed over. The log is signed, not secret; no
/// credential travels in this request.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct JoinKeyringPayload {
    keyring_id: String,
    member_label: String,
    keyring_events: Vec<String>,
    queue: QueueDisposition,
}

/// Where one vault of the keyring is read from when the extension opens it.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum KeyringVaultSource {
    /// The records the web app handed over when it added the extension.
    #[serde(rename_all = "camelCase")]
    Records {
        event_log_records: Vec<ExtensionEventLogRecord>,
    },
    /// A sync provider the session already holds, by id, so no credential
    /// travels in this request: vaults created later arrive this way.
    #[serde(rename_all = "camelCase")]
    Mount { mount_provider_id: String },
}

/// Open one vault of the joined keyring with the key the keyring grants
/// this app.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ConnectKeyringVaultPayload {
    vault_store_id: String,
    source: KeyringVaultSource,
    queue: QueueDisposition,
}

/// Bring the unlocked keyring's log up to date from its sync providers and
/// list the vaults the extension does not pair yet. The extension names the
/// vaults it pairs; no credential travels in this request.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct RefreshKeyringVaultsPayload {
    paired_vault_store_ids: Vec<String>,
    queue: QueueDisposition,
}

/// Start connecting one more keyring; `label` names the new local keyring
/// when the next keyring needs its own app key.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BeginKeyringConnectionPayload {
    label: String,
    queue: QueueDisposition,
}

/// Use another keyring of this extension: select the local keyring that
/// owns the app key and lock the current one until it is unlocked.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ActivateKeyringPayload {
    app_id: String,
    queue: QueueDisposition,
}

#[cfg(test)]
mod tests {
    use super::super::request::{ExtensionSessionRequest, ExtensionSessionRequestValidation};

    const JOIN_KEYRING: &str = r#"{"type":"nook:extension-session-join-keyring","payload":{"keyringId":"identity-1","memberLabel":"Nook Extension","keyringEvents":["event-1"],"queue":{"kind":"message-default"}}}"#;

    #[test]
    fn joining_a_keyring_carries_its_log_and_no_credential() -> anyhow::Result<()> {
        assert_eq!(
            ExtensionSessionRequestValidation::from(JOIN_KEYRING),
            ExtensionSessionRequestValidation::Accepted
        );
        let request: ExtensionSessionRequest = serde_json::from_str(JOIN_KEYRING)?;
        assert!(matches!(request, ExtensionSessionRequest::JoinKeyring(_)));
        let with_token = JOIN_KEYRING.replace(
            r#""keyringEvents":["event-1"],"#,
            r#""keyringEvents":["event-1"],"githubPat":"ghp_secret","#,
        );
        assert_eq!(
            ExtensionSessionRequestValidation::from(with_token.as_str()),
            ExtensionSessionRequestValidation::Rejected
        );
        Ok(())
    }

    #[test]
    fn a_keyring_vault_opens_from_handed_over_records_or_a_mount() {
        let from_records = r#"{"type":"nook:extension-session-connect-keyring-vault","payload":{"vaultStoreId":"store_abcdefghijk","source":{"kind":"records","eventLogRecords":[]},"queue":{"kind":"message-default"}}}"#;
        let from_mount = r#"{"type":"nook:extension-session-connect-keyring-vault","payload":{"vaultStoreId":"store_abcdefghijk","source":{"kind":"mount","mountProviderId":"provider-1"},"queue":{"kind":"message-default"}}}"#;
        for request in [from_records, from_mount] {
            assert_eq!(
                ExtensionSessionRequestValidation::from(request),
                ExtensionSessionRequestValidation::Accepted
            );
        }
        // A mount carries its id only, never a credential.
        let with_token = from_mount.replace(
            r#""mountProviderId":"provider-1""#,
            r#""mountProviderId":"provider-1","githubPat":"ghp_secret""#,
        );
        assert_eq!(
            ExtensionSessionRequestValidation::from(with_token.as_str()),
            ExtensionSessionRequestValidation::Rejected
        );
    }

    #[test]
    fn refreshing_keyring_vaults_names_paired_vaults_and_no_credential() {
        let request = r#"{"type":"nook:extension-session-refresh-keyring-vaults","payload":{"pairedVaultStoreIds":["store_abcdefghijk"],"queue":{"kind":"message-default"}}}"#;
        assert_eq!(
            ExtensionSessionRequestValidation::from(request),
            ExtensionSessionRequestValidation::Accepted
        );
        let with_provider = request.replace(
            r#""pairedVaultStoreIds""#,
            r#""providers":[],"pairedVaultStoreIds""#,
        );
        assert_eq!(
            ExtensionSessionRequestValidation::from(with_provider.as_str()),
            ExtensionSessionRequestValidation::Rejected
        );
    }

    #[test]
    fn connecting_another_keyring_carries_its_name() {
        let begin = r#"{"type":"nook:extension-session-begin-keyring-connection","payload":{"label":"Work","queue":{"kind":"message-default"}}}"#;
        let cancel = r#"{"type":"nook:extension-session-cancel-keyring-connection","payload":{"queue":{"kind":"message-default"}}}"#;
        let activate = r#"{"type":"nook:extension-session-activate-keyring","payload":{"appId":"app-1","queue":{"kind":"message-default"}}}"#;
        for request in [begin, cancel, activate] {
            assert_eq!(
                ExtensionSessionRequestValidation::from(request),
                ExtensionSessionRequestValidation::Accepted
            );
        }
        assert_eq!(
            ExtensionSessionRequestValidation::from(
                begin.replace(r#""label":"Work","#, "").as_str()
            ),
            ExtensionSessionRequestValidation::Rejected
        );
    }
}
