//! New independently versioned children must go through Nested<F>. These
//! numbered contracts retain direct references to protect bytes already signed
//! or persisted. Exceptions do not carry over to the next parent revision.
use nook_app_common::ObjectId::{
    CreationRpId, DeviceMode, DeviceSigningPublicKey, EpochMetadataState, EpochVaultName,
    IdentityControlOperation, IdentityEvent, IdentityMountTarget, IdentityProvenance,
    LocalIdentityKeyring, MemberDevice, RecordTypeDeclaration, RecoveryStrength, ReplicationType,
    S3KeyPrefix, SecretType, SentinelConfiguration, StoredVaultYaml, VaultEvent, VaultMetaRecord,
    VaultName, VaultOperation, VaultStoreIdentity, VaultType, WrappedDeviceIdentity,
};

use super::document::Graph;
use super::{Result, err};

impl Graph {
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
        let fixed = match (outer, parent.version) {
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
            (IdentityEvent, 1 | 2) => {
                matches!(inner, DeviceSigningPublicKey | IdentityControlOperation)
                    && matches!(carrier,
                        "nook_event_log::identity_control::wire::IdentityEventBody"
                        | "nook_event_log::identity_control::wire::storage::TypedFields")
                // Only the V2 draft reader still accepts unwrapped evidence.
                || (parent.version == 2 && inner == IdentityProvenance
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
        match (fixed, payload.version) {
            (true, 1) => Ok(()),
            _ => Err(err(format!(
                "{owner} directly embeds {child}; use Nested with the registered child family"
            ))),
        }
    }

    // These pre-existing components have no independent discriminator. Their
    // complete enum definitions stay in the named owner's V1 descriptor.
    pub(super) fn frozen_component(&self, edge: (&str, &str)) -> bool {
        match edge {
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
fn identity_exceptions_do_not_authorize_new_fields_outside_signed_and_draft_carriers() {
    use super::document::{Declaration, Family};

    let mut graph = Graph::default();
    for (name, id, version) in [
        ("event", IdentityEvent, 2),
        ("signed-key", DeviceSigningPublicKey, 1),
        ("operation", IdentityControlOperation, 1),
        ("evidence", IdentityProvenance, 1),
    ] {
        graph.families.insert(
            name.into(),
            Family {
                id,
                history: vec![name.into()],
            },
        );
        graph.versions.insert(
            name.into(),
            Declaration {
                family: name.into(),
                version,
            },
        );
    }

    let body = "nook_event_log::identity_control::wire::IdentityEventBody";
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
