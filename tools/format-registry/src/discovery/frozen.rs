//! New independently versioned fields store the child family enum. These
//! numbered contracts retain direct references to protect bytes already signed
//! or persisted. Exceptions do not carry over to the next parent revision.
use nook_app_common::ObjectId::{
    DeviceSigningPublicKey, EpochMetadataState, EpochVaultName, KeyringControlOperation,
    KeyringDirectory, KeyringEvent, KeyringMountTarget, MemberDevice, RecordTypeDeclaration,
    RecoveryStrength, S3KeyPrefix, SecretType, VaultEvent, VaultMetaRecord, VaultOperation,
};
use serde_json::Value;

use super::document::Graph;
use super::{DiscoveryError, Result};

const DIRECTORY_V1: &str = "nook_auth2::auth::keyring_directory::KeyringDirectoryV1";
const DIRECTORY_MEMBER: &str = "nook_auth2::auth::keyring::KeyringMember";
const MEMBER_KEY_V1: &str = "nook_auth2::wire::metadata::DeviceSigningPublicKeyV1";

impl Graph {
    // Rustdoc's dependency set coalesces duplicate types. Inspect each field,
    // including container arguments, before granting the one scalar exception.
    fn directory_signing_slot(fields: &[Value]) -> bool {
        let mut found = false;
        for field in fields {
            let mut pending = vec![&field["ty"]];
            while let Some(node) = pending.pop() {
                match node {
                    Value::Object(_) if node["path"] == MEMBER_KEY_V1 => {
                        if found
                            || field["name"] != "signing_public_key"
                            || field["ty"]["path"] != MEMBER_KEY_V1
                            || !node["args"].is_null()
                        {
                            return false;
                        }
                        found = true;
                    }
                    Value::Object(map) => pending.extend(map.values()),
                    Value::Array(items) => pending.extend(items),
                    _ => {}
                }
            }
        }
        found
    }

    // This namespace already stored the key before its directory had a
    // registry entry. Keep the key's original V1 format list. The directory
    // itself records the edge, and both shapes are checked independently.
    pub(super) fn predates_directory_registration(
        &self,
        route: (&str, &str, &str),
    ) -> Result<bool> {
        if route != ("identityDirectory", DIRECTORY_V1, MEMBER_KEY_V1) {
            return Ok(false);
        }
        self.fixed_child((DIRECTORY_V1, DIRECTORY_MEMBER, MEMBER_KEY_V1))?;
        let member = self.shape(DIRECTORY_MEMBER)?;
        let fields = super::document::array(&member.definition["body"]["fields"])?;
        if !Self::directory_signing_slot(fields) {
            return Err(DiscoveryError::DirectorySigningKey);
        }
        Ok(true)
    }

    pub(super) fn fixed_child(&self, edge: (&str, &str, &str)) -> Result<()> {
        let (owner, carrier, child) = edge;
        let parent =
            self.versions
                .get(owner)
                .ok_or_else(|| DiscoveryError::MissingParentPayload {
                    owner: owner.to_string(),
                })?;
        let payload =
            self.versions
                .get(child)
                .ok_or_else(|| DiscoveryError::MissingChildPayload {
                    child: child.to_string(),
                })?;
        let outer = self.family(&parent.family)?.id;
        let inner = self.family(&payload.family)?.id;
        let fixed = match (outer, parent.version.get(), inner, payload.version.get()) {
            // Signed inputs and the partitioner pin each scalar to the exact
            // revision used by this writer. Tagged children need no exception.
            (VaultEvent, 2, VaultOperation, 2)
            | (VaultEvent, 2, DeviceSigningPublicKey, 1)
            | (VaultOperation, 2, EpochMetadataState, 2)
            | (VaultOperation, 2, SecretType | DeviceSigningPublicKey | EpochVaultName, 1)
            | (RecordTypeDeclaration, 1, SecretType, 1)
            | (VaultMetaRecord, 2, SecretType | DeviceSigningPublicKey, 1)
            | (
                KeyringControlOperation,
                1,
                RecoveryStrength | DeviceSigningPublicKey | KeyringMountTarget | MemberDevice,
                1,
            )
            | (KeyringMountTarget, 1, S3KeyPrefix, 1) => true,
            (EpochMetadataState, 2, RecordTypeDeclaration, 1) => {
                carrier == "nook_auth2::records::StoredSecretRecord"
            }
            (KeyringDirectory, 1, DeviceSigningPublicKey, 1) => {
                (owner, carrier, child) == (DIRECTORY_V1, DIRECTORY_MEMBER, MEMBER_KEY_V1)
            }
            (KeyringEvent, 2, DeviceSigningPublicKey | KeyringControlOperation, 1) => {
                carrier == "nook_event_log::keyring_control::wire::KeyringEventBody"
            }
            _ => false,
        };
        if fixed {
            return Ok(());
        }
        Err(DiscoveryError::UntaggedChild {
            owner: owner.to_string(),
            child: child.to_string(),
        })
    }

    // These pre-existing components have no independent discriminator. Their
    // complete enum definitions stay in the named owner's original descriptor.
    pub(super) fn frozen_component(&self, edge: (&str, &str)) -> bool {
        match edge {
            (
                "nook_wasm::storage::keyring::simple_genesis::PendingSimpleGenesisV1",
                "nook_wasm::storage::keyring::simple_genesis::PendingSimpleGenesisEvent",
            )
            | (
                "nook_wasm::storage::keyring::reconciliation::progress::PendingKeyringReconciliationV2",
                "nook_wasm::storage::keyring::reconciliation::progress::PendingKeyringReconciliationProgress",
            )
            | (
                "nook_wasm::storage::keyring::recovery::cleanup::LocalKeyringRecoveryV1",
                "nook_wasm::storage::keyring::recovery::target::RetiredInstallation",
            )
            | (
                DIRECTORY_V1,
                "nook_auth2::auth::keyring_directory::KeyringSelection"
                | "nook_auth2::auth::keyring::KeyringVaultDekEpoch"
                | "nook_auth2::member_label::MemberLabelState",
            )
            | (
                "nook_core::vault::device_access::DeviceAccessProfileV1",
                "nook_auth2::wire::keyring::PasskeyObservedPlatform",
            ) => true,
            ("nook_core::vault::device_access::DeviceAccessProfileV1", component) => matches!(
                component.strip_prefix("nook_core::vault::device_access::"),
                Some(
                    "credential_profile::DeviceCredentialProfile"
                        | "passkey_observation::PasskeyObservedBrowser"
                        | "passkey_observation::AuthenticatorGuidEvidence"
                        | "passkey_observation::PasskeyBackupState"
                        | "passkey_observation::PasskeyTransport"
                        | "passkey_observation::PasskeyAuthenticatorAttachment"
                        | "passkey_observation::PasskeyLastUsedAtEvidence"
                        | "passkey_observation::PasskeyCreatedAtEvidence"
                )
            ),
            (
                "nook_core::secrets::secret_types::PasskeySecretV1",
                "nook_core::secrets::secret_types::PasskeyCredentialKey",
            )
            | (
                "nook_core::vault::vault_search_catalog::SecretSearchCatalogBucketV1",
                "nook_core::secrets::secret_view::SecretListItemData"
                | "nook_core::secrets::personal_data::identity_document::IdentityDocumentKind",
            ) => true,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::discovery::document::{Declaration, Family};

    #[test]
    fn a_directory_member_cannot_gain_a_second_frozen_key() {
        use serde_json::json;

        let key = json!({"path":MEMBER_KEY_V1,"args":null});
        let signing = json!({"name":"signing_public_key","ty":key});
        assert!(Graph::directory_signing_slot(std::slice::from_ref(
            &signing
        )));
        let nested = json!({"path":"alloc::vec::Vec","args":[key]});
        for ty in [key, nested] {
            let other = json!({"name":"other","ty":ty});
            assert!(!Graph::directory_signing_slot(&[signing.clone(), other]));
        }
    }

    #[test]
    fn keyring_exceptions_apply_only_to_the_original_signed_body_and_directory_member() {
        let mut graph = Graph::default();
        for (name, id, version) in [
            ("event", KeyringEvent, 2),
            (DIRECTORY_V1, KeyringDirectory, 1),
            ("directory-v2", KeyringDirectory, 2),
            (MEMBER_KEY_V1, DeviceSigningPublicKey, 1),
            ("signed-key", DeviceSigningPublicKey, 1),
            ("operation", KeyringControlOperation, 1),
            ("evidence", nook_app_common::ObjectId::KeyringProvenance, 1),
        ] {
            graph.families.insert(
                name.into(),
                Family {
                    id,
                    current: name.into(),
                    advances: false,
                },
            );
            graph.versions.insert(
                name.into(),
                Declaration {
                    family: name.into(),
                    version: nook_app_common::ObjectVersion::new(version),
                },
            );
        }

        let body = "nook_event_log::keyring_control::wire::KeyringEventBody";
        assert!(
            graph
                .fixed_child((DIRECTORY_V1, DIRECTORY_MEMBER, MEMBER_KEY_V1))
                .is_ok()
        );
        for invalid in [
            ("directory-v2", DIRECTORY_MEMBER, MEMBER_KEY_V1),
            (DIRECTORY_V1, "sibling", MEMBER_KEY_V1),
            (DIRECTORY_V1, DIRECTORY_MEMBER, "signed-key"),
        ] {
            assert!(graph.fixed_child(invalid).is_err());
        }
        for child in ["signed-key", "operation"] {
            assert!(graph.fixed_child(("event", body, child)).is_ok());
            for other in ["event", "sibling"] {
                assert!(graph.fixed_child(("event", other, child)).is_err());
            }
        }
        for other in ["event", body] {
            assert!(graph.fixed_child(("event", other, "evidence")).is_err());
        }
        let profile = "nook_core::vault::device_access::DeviceAccessProfileV1";
        let platform = "nook_auth2::wire::keyring::PasskeyObservedPlatform";
        assert!(graph.frozen_component((profile, platform)));
        assert!(!graph.frozen_component((DIRECTORY_V1, platform)));
        assert!(!graph.frozen_component((
            "nook_core::vault::device_access::DeviceAccessProfileV2",
            platform,
        )));
        assert!(!graph.frozen_component((
            profile,
            "nook_core::vault::device_access::passkey_observation::PasskeyObservedPlatform",
        )));
        assert!(!graph.frozen_component((profile, "other::PasskeyObservedPlatform")));
    }
}
