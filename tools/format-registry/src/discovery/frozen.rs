//! New independently versioned children must go through Nested<F>. These
//! numbered contracts retain direct references to protect bytes already signed
//! or persisted. Exceptions do not carry over to the next parent revision.
use nook_app_common::ObjectId::{
    CreationRpId, DeviceMode, DeviceSigningPublicKey, EpochMetadataState, EpochVaultName,
    IdentityControlOperation, IdentityDirectory, IdentityEvent, IdentityMountTarget,
    IdentityProvenance, LocalIdentityKeyring, MemberDevice, RecordTypeDeclaration,
    RecoveryStrength, ReplicationType, S3KeyPrefix, SecretType, SentinelConfiguration,
    StoredVaultYaml, VaultEvent, VaultMetaRecord, VaultName, VaultOperation, VaultStoreIdentity,
    VaultType, WrappedDeviceIdentity,
};
use serde_json::Value;

use super::document::Graph;
use super::{Result, err};

const DIRECTORY_V1: &str = "nook_auth2::auth::identity_directory::IdentityDirectoryV1";
const DIRECTORY_MEMBER: &str = "nook_auth2::auth::identity::IdentityMember";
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
            return Err(err(
                "expected a single identity_directory_v1 member signing key",
            ));
        }
        Ok(true)
    }

    pub(super) fn fixed_child(&self, edge: (&str, &str, &str)) -> Result<()> {
        let (owner, carrier, child) = edge;
        let parent = self
            .versions
            .get(owner)
            .ok_or_else(|| err(format!("no payload {owner}")))?;
        let payload = self
            .versions
            .get(child)
            .ok_or_else(|| err(format!("no payload {child}")))?;
        let outer = self.family(&parent.family)?.id;
        let inner = self.family(&payload.family)?.id;
        let fixed = match (outer, parent.version.get()) {
            // The original signed event inputs never change in place.
            (VaultEvent, 1) => matches!(inner, DeviceSigningPublicKey | VaultOperation),
            (VaultOperation, 1) => matches!(
                inner,
                SecretType | DeviceSigningPublicKey | EpochMetadataState | EpochVaultName
            ),
            (EpochMetadataState, 1) => matches!(inner, RecordTypeDeclaration),
            (IdentityControlOperation, 1) => matches!(
                inner,
                RecoveryStrength | DeviceSigningPublicKey | IdentityMountTarget | MemberDevice
            ),
            (IdentityMountTarget, 1) => matches!(inner, S3KeyPrefix),
            // The identity_directory_v1 namespace stores an untagged
            // member signing key. No other carrier may reuse this exception.
            (IdentityDirectory, 1) => {
                inner == DeviceSigningPublicKey
                    && (owner, carrier, child) == (DIRECTORY_V1, DIRECTORY_MEMBER, MEMBER_KEY_V1)
            }
            (IdentityEvent, 1 | 2) => {
                matches!(inner, DeviceSigningPublicKey | IdentityControlOperation)
                    && matches!(carrier,
                        "nook_event_log::identity_control::wire::IdentityEventBody"
                        | "nook_event_log::identity_control::wire::storage::TypedFields")
                // Only the V2 draft reader still accepts unwrapped evidence.
                || (parent.version.get() == 2 && inner == IdentityProvenance
                    && carrier == "nook_event_log::identity_control::wire::storage::ProvenanceInput")
            }
            // Legacy readers and the projection's original partitioner.
            (IdentityProvenance, 1) => inner == CreationRpId && owner == carrier,
            (LocalIdentityKeyring, 1) => matches!(inner, WrappedDeviceIdentity),
            (RecordTypeDeclaration, 1) => matches!(inner, SecretType),
            (StoredVaultYaml, 1) => matches!(
                inner,
                RecordTypeDeclaration
                    | ReplicationType
                    | SentinelConfiguration
                    | VaultType
                    | DeviceMode
                    | VaultName
                    | VaultStoreIdentity
            ),
            (VaultMetaRecord, 1) => matches!(inner, SecretType | DeviceSigningPublicKey),
            _ => false,
        };
        match (fixed, payload.version.get()) {
            (true, 1) => Ok(()),
            _ => Err(err(format!(
                "{owner} directly embeds {child}; use Nested with the registered child family"
            ))),
        }
    }

    // These pre-existing components have no independent discriminator. Their
    // complete enum definitions stay in the named owner's original descriptor.
    pub(super) fn frozen_component(&self, edge: (&str, &str)) -> bool {
        match edge {
            (
                "nook_wasm::storage::identity_record::simple_genesis::PendingSimpleGenesisV1",
                "nook_wasm::storage::identity_record::simple_genesis::PendingSimpleGenesisEvent",
            )
            | (
                "nook_wasm::storage::identity_record::reconciliation::progress::PendingIdentityReconciliationV2",
                "nook_wasm::storage::identity_record::reconciliation::progress::PendingIdentityReconciliationProgress",
            )
            | (
                "nook_wasm::storage::identity_record::recovery::cleanup::LocalIdentityRecoveryV1",
                "nook_wasm::storage::identity_record::recovery::target::RetiredInstallation",
            )
            | (
                DIRECTORY_V1,
                "nook_auth2::auth::identity_directory::IdentitySelection"
                | "nook_auth2::auth::identity::IdentityVaultDekEpoch"
                | "nook_auth2::member_label::MemberLabelState",
            ) => true,
            ("nook_core::vault::device_access::DeviceAccessProfileV1", component) => matches!(
                component.strip_prefix("nook_core::vault::device_access::"),
                Some(
                    "credential_profile::DeviceCredentialProfile"
                        | "passkey_observation::PasskeyObservedPlatform"
                        | "passkey_observation::PasskeyObservedBrowser"
                        | "passkey_observation::AuthenticatorGuidEvidence"
                        | "passkey_observation::PasskeyBackupState"
                        | "passkey_observation::PasskeyTransport"
                        | "passkey_observation::PasskeyAuthenticatorAttachment"
                        | "passkey_observation::PasskeyLastUsedAtEvidence"
                        | "passkey_observation::PasskeyCreatedAtEvidence"
                        | "passkey_observation::PasskeyLastUsedAtEvidenceWire"
                        | "passkey_observation::PasskeyCreatedAtEvidenceWire"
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
fn identity_exceptions_do_not_authorize_new_fields_outside_signed_and_draft_carriers() {
    use super::document::{Declaration, Family};

    let mut graph = Graph::default();
    for (name, id, version) in [
        ("event", IdentityEvent, 2),
        (DIRECTORY_V1, IdentityDirectory, 1),
        ("directory-v2", IdentityDirectory, 2),
        (MEMBER_KEY_V1, DeviceSigningPublicKey, 1),
        ("signed-key", DeviceSigningPublicKey, 1),
        ("operation", IdentityControlOperation, 1),
        ("evidence", IdentityProvenance, 1),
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

    let body = "nook_event_log::identity_control::wire::IdentityEventBody";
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
    let reader = "nook_event_log::identity_control::wire::storage::TypedFields";
    let draft = "nook_event_log::identity_control::wire::storage::ProvenanceInput";
    for child in ["signed-key", "operation"] {
        for carrier in [body, reader] {
            assert!(graph.fixed_child(("event", carrier, child)).is_ok());
        }
        for other in ["event", "sibling", draft] {
            assert!(graph.fixed_child(("event", other, child)).is_err());
        }
    }
    assert!(graph.fixed_child(("event", draft, "evidence")).is_ok());
    for other in ["event", body, reader] {
        assert!(graph.fixed_child(("event", other, "evidence")).is_err());
    }
}
