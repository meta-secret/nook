//! Published descriptors contain Rust names as well as Serde names. Keep the
//! exact source paths that changed in the keyring, Auth2 and event refactors.
//! Other revisions and modules retain their compiler paths.
use serde_json::{Value, json};

use super::{DiscoveryError, Result};

pub(super) fn published_path(path: &str) -> &str {
    match path {
        "nook_auth2::auth::domain_numbers::KeyringControlEpoch" => {
            "nook_auth2::auth::domain_numbers::IdentityControlEpoch"
        }
        "nook_auth2::auth::keyring::KeyringId" => "nook_auth2::auth::identity::IdentityId",
        "nook_auth2::auth::keyring::KeyringMember" => "nook_auth2::auth::identity::IdentityMember",
        "nook_auth2::auth::keyring::Keyring" => "nook_auth2::auth::identity::IdentityRecord",
        "nook_auth2::auth::keyring::KeyringInviteId" => {
            "nook_auth2::auth::identity::IdentityInviteId"
        }
        "nook_auth2::auth::keyring::KeyringVaultDek" => {
            "nook_auth2::auth::identity::IdentityVaultDek"
        }
        "nook_auth2::auth::keyring::KeyringVaultDekEpoch" => {
            "nook_auth2::auth::identity::IdentityVaultDekEpoch"
        }
        "nook_auth2::auth::keyring::MemberDekEnvelope" => {
            "nook_auth2::auth::identity::MemberDekEnvelope"
        }
        "nook_auth2::auth::keyring_directory::KeyringDirectoryV1" => {
            "nook_auth2::auth::identity_directory::IdentityDirectoryV1"
        }
        "nook_auth2::auth::keyring_directory::KeyringSelection" => {
            "nook_auth2::auth::identity_directory::IdentitySelection"
        }
        "nook_auth2::auth::keyring_directory::public_name::PublicKeyringLabel" => {
            "nook_auth2::auth::identity_directory::public_name::PublicKeyringLabel"
        }
        "nook_auth2::auth::local_key_store::LocalKeyStoreEntryV2" => {
            "nook_auth2::auth::local_identity_keyring::LocalIdentityKeyringEntryV2"
        }
        "nook_auth2::auth::local_key_store::LocalKeyStoreV2" => {
            "nook_auth2::auth::local_identity_keyring::LocalIdentityKeyringV2"
        }
        "nook_auth2::wire::keyring::PasskeyObservedPlatform" => {
            "nook_core::vault::device_access::passkey_observation::PasskeyObservedPlatform"
        }
        "nook_auth2::wire::metadata::KeyringVaultEventId" => {
            "nook_auth2::wire::metadata::IdentityVaultEventId"
        }
        "nook_auth2::wire::provider_names::MemberSealedName" => {
            "nook_event_log::identity_control::wire::MemberSealedName"
        }
        "nook_event_log::event_bytes::GitObjectId" => {
            "nook_wasm::storage::github_events::discovery::GitSha"
        }
        "nook_event_log::keyring_control::wire::KeyringControlOperationV1" => {
            "nook_event_log::identity_control::wire::IdentityControlOperationV1"
        }
        "nook_event_log::keyring_control::wire::KeyringEventBody" => {
            "nook_event_log::identity_control::wire::IdentityEventBody"
        }
        "nook_event_log::keyring_control::wire::KeyringEventSchemaVersion" => {
            "nook_event_log::identity_control::wire::IdentityEventSchemaVersion"
        }
        "nook_event_log::keyring_control::wire::KeyringEventV2" => {
            "nook_event_log::identity_control::wire::IdentityEventV2"
        }
        "nook_event_log::keyring_control::wire::KeyringInvite" => {
            "nook_event_log::identity_control::wire::IdentityInvite"
        }
        "nook_event_log::keyring_control::wire::KeyringMemberKeys" => {
            "nook_event_log::identity_control::wire::IdentityMemberKeys"
        }
        "nook_event_log::keyring_control::wire::KeyringMountTargetV1" => {
            "nook_event_log::identity_control::wire::IdentityMountTargetV1"
        }
        "nook_event_log::keyring_control::wire::KeyringProviderMount" => {
            "nook_event_log::identity_control::wire::IdentityProviderMount"
        }
        "nook_event_log::keyring_control::wire::KeyringVaultDekGrant" => {
            "nook_event_log::identity_control::wire::IdentityVaultDekGrant"
        }
        "nook_event_log::keyring_control::wire::MemberDeviceV1" => {
            "nook_event_log::identity_control::wire::MemberDeviceV1"
        }
        "nook_event_log::keyring_control::wire::MemberVaultDek" => {
            "nook_event_log::identity_control::wire::MemberVaultDek"
        }
        "nook_event_log::keyring_control::wire::ProviderMountId" => {
            "nook_event_log::identity_control::wire::ProviderMountId"
        }
        "nook_event_log::keyring_control::wire::S3MountTarget" => {
            "nook_event_log::identity_control::wire::S3MountTarget"
        }
        "nook_event_log::keyring_control::provenance::CreationOrigin" => {
            "nook_event_log::identity_control::provenance::CreationOrigin"
        }
        "nook_event_log::keyring_control::provenance::CreationRpIdV1" => {
            "nook_event_log::identity_control::provenance::CreationRpIdV1"
        }
        "nook_event_log::keyring_control::provenance::KeyringProvenanceV2" => {
            "nook_event_log::identity_control::provenance::IdentityProvenanceV2"
        }
        "nook_event_log::keyring_control::provenance::MemberSealedPlatform" => {
            "nook_event_log::identity_control::provenance::MemberSealedPlatform"
        }
        "nook_event_log::keyring_control::provenance::ObservedRpId" => {
            "nook_event_log::identity_control::provenance::ObservedRpId"
        }
        "nook_wasm::storage::keyring::reconciliation::progress::PendingKeyringReconciliationProgress" => {
            "nook_wasm::storage::identity_record::reconciliation::progress::PendingIdentityReconciliationProgress"
        }
        "nook_wasm::storage::keyring::reconciliation::progress::PendingKeyringReconciliationV2" => {
            "nook_wasm::storage::identity_record::reconciliation::progress::PendingIdentityReconciliationV2"
        }
        "nook_wasm::storage::keyring::recovery::cleanup::LocalKeyringRecoveryV1" => {
            "nook_wasm::storage::identity_record::recovery::cleanup::LocalIdentityRecoveryV1"
        }
        "nook_wasm::storage::keyring::recovery::target::RetiredInstallation" => {
            "nook_wasm::storage::identity_record::recovery::target::RetiredInstallation"
        }
        "nook_wasm::storage::keyring::simple_genesis::PendingSimpleGenesisV1" => {
            "nook_wasm::storage::identity_record::simple_genesis::PendingSimpleGenesisV1"
        }
        "nook_wasm::storage::keyring::simple_genesis::PendingSimpleGenesisEvent" => {
            "nook_wasm::storage::identity_record::simple_genesis::PendingSimpleGenesisEvent"
        }
        _ => path,
    }
}

#[derive(Clone, Copy)]
struct Rename {
    member: &'static str,
    published: &'static str,
    wire: &'static str,
}

const KEYRING_ID: Rename = Rename {
    member: "keyring_id",
    published: "identity_id",
    wire: "identity_id",
};

pub(super) fn archive_members(owner: &str, definition: &mut Value) -> Result<()> {
    let renames: &[Rename] = match owner {
        "nook_auth2::auth::keyring::Keyring"
        | "nook_event_log::keyring_control::wire::KeyringEventBody" => &[KEYRING_ID],
        "nook_auth2::auth::local_key_store::LocalKeyStoreEntryV2"
        | "nook_wasm::storage::keyring::simple_genesis::PendingSimpleGenesisV1" => &[Rename {
            wire: "identityId",
            ..KEYRING_ID
        }],
        "nook_auth2::auth::keyring_directory::KeyringDirectoryV1" => &[Rename {
            member: "keyrings",
            published: "identities",
            wire: "identities",
        }],
        "nook_wasm::storage::keyring::recovery::cleanup::LocalKeyringRecoveryV1" => &[Rename {
            member: "has_remaining_local_keyrings",
            published: "has_remaining_local_identities",
            wire: "has_remaining_local_identities",
        }],
        "nook_event_log::keyring_control::wire::KeyringControlOperationV1" => &[
            Rename {
                member: "KeyringCreated",
                published: "IdentityCreated",
                wire: "identity-created",
            },
            Rename {
                member: "KeyringNamed",
                published: "IdentityNamed",
                wire: "identity-named",
            },
            Rename {
                member: "KeyringPublicNameSet",
                published: "IdentityPublicNameSet",
                wire: "identity-public-name-set",
            },
        ],
        _ => return Ok(()),
    };
    for rename in renames {
        rename.apply(owner, definition)?;
    }
    Ok(())
}

impl Rename {
    fn apply(self, owner: &str, definition: &mut Value) -> Result<()> {
        let Self {
            member,
            published,
            wire,
        } = self;
        let mismatch = || DiscoveryError::KeyringRename {
            owner: owner.into(),
            member,
            wire,
        };
        let list = match definition["kind"].as_str() {
            Some("enum") => "/variants",
            Some("struct") => "/body/fields",
            _ => return Err(mismatch()),
        };
        let index = definition
            .pointer(list)
            .and_then(Value::as_array)
            .and_then(|members| members.iter().position(|item| item["name"] == member))
            .ok_or_else(mismatch)?;
        // An alias, default, hook, or directional rename changes the contract.
        // Only remove the annotation needed for this precise source rename.
        let names = &definition["serdeNames"][index];
        if names["read"] != wire || names["write"] != wire {
            return Err(mismatch());
        }
        let item = &mut definition.pointer_mut(list).ok_or_else(mismatch)?[index];
        if item["attrs"] != json!([format!(r#"#[serde(rename = "{wire}")]"#)]) {
            return Err(mismatch());
        }
        item["name"] = published.into();
        item["attrs"] = json!([]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::{RootFormat, serde_model};
    use super::*;

    #[test]
    fn only_the_published_revisions_and_routes_are_remapped() {
        assert_eq!(
            published_path("nook_auth2::auth::keyring::Keyring"),
            "nook_auth2::auth::identity::IdentityRecord"
        );
        assert_eq!(
            published_path("nook_event_log::keyring_control::wire::KeyringEventV2"),
            "nook_event_log::identity_control::wire::IdentityEventV2"
        );
        assert_eq!(
            published_path("nook_auth2::wire::keyring::PasskeyObservedPlatform"),
            "nook_core::vault::device_access::passkey_observation::PasskeyObservedPlatform"
        );
        assert_eq!(
            published_path("nook_auth2::wire::provider_names::MemberSealedName"),
            "nook_event_log::identity_control::wire::MemberSealedName"
        );
        assert_eq!(
            published_path("nook_event_log::event_bytes::GitObjectId"),
            "nook_wasm::storage::github_events::discovery::GitSha"
        );
        for path in [
            "nook_event_log::keyring_control::wire::KeyringEventV3",
            "nook_event_log::keyring_control::wire::MemberSealedName",
            "nook_auth2::wire::keyring::PasskeyObservedPlatformV2",
            "nook_auth2::wire::provider_names::MemberSealedNameV2",
            "unrelated::keyring::Keyring",
            "nook_auth2::auth::device_identity::DeviceIdentity",
        ] {
            assert_eq!(published_path(path), path);
        }
        for (format, expected) in [
            (
                RootFormat::PendingKeyringReconciliation,
                "pendingIdentityReconciliation",
            ),
            (RootFormat::LocalKeyringRecovery, "localIdentityRecovery"),
            (RootFormat::KeyringDirectory, "identityDirectory"),
            (RootFormat::KeyringEvent, "identityEvent"),
            (RootFormat::LocalKeyStore, "localIdentityKeyring"),
        ] {
            let route: &'static str = format.into();
            assert_eq!(route, expected);
        }
    }

    #[test]
    fn keyring_field_requires_both_wire_names_and_no_other_serde_changes() -> Result<()> {
        let owner = "nook_auth2::auth::keyring::Keyring";
        let field = json!({"name":"keyring_id","attrs":[r#"#[serde(rename = "identity_id")]"#],"ty":{"primitive":"u32"}});
        let source = json!({"kind":"struct","attrs":[],"name":"Keyring","body":{"style":"struct","fields":[field]}});
        let mut descriptor = serde_model::definition(&source)?;
        for direction in ["read", "write"] {
            let mut changed = descriptor.clone();
            changed["serdeNames"][0][direction] = "keyring_id".into();
            assert!(matches!(
                archive_members(owner, &mut changed),
                Err(DiscoveryError::KeyringRename { .. })
            ));
        }
        let mut alias = descriptor.clone();
        alias["body"]["fields"][0]["attrs"][0] =
            r#"#[serde(rename = "identity_id", alias = "keyring_id")]"#.into();
        assert!(matches!(
            archive_members(owner, &mut alias),
            Err(DiscoveryError::KeyringRename { .. })
        ));
        archive_members(owner, &mut descriptor)?;
        assert_eq!(
            descriptor["body"]["fields"][0],
            json!({"name":"identity_id","attrs":[],"ty":{"primitive":"u32"}})
        );
        Ok(())
    }

    #[test]
    fn operation_variants_retain_their_signed_names() -> Result<()> {
        let variants = [
            ("KeyringCreated", "identity-created"),
            ("KeyringNamed", "identity-named"),
            ("KeyringPublicNameSet", "identity-public-name-set"),
        ].map(|(name, wire)| json!({"name":name, "attrs":[format!(r#"#[serde(rename = "{wire}")]"#)], "body":{"style":"unit","fields":[]}}));
        let mut descriptor = serde_model::definition(&json!({
            "kind":"enum","attrs":[],"name":"KeyringControlOperationV1","variants":variants
        }))?;
        let signed_names = descriptor["serdeNames"].clone();
        archive_members(
            "nook_event_log::keyring_control::wire::KeyringControlOperationV1",
            &mut descriptor,
        )?;
        assert_eq!(descriptor["serdeNames"], signed_names);
        assert_eq!(descriptor["variants"][0]["name"], "IdentityCreated");
        assert_eq!(descriptor["variants"][1]["name"], "IdentityNamed");
        assert_eq!(descriptor["variants"][2]["name"], "IdentityPublicNameSet");
        Ok(())
    }
}
