//! Readers used only on the baseline → isolated transition. Format dispatch
//! happens before decoding. A rejected record never selects another reader.
use super::migration::VaultGenerationChange;
use super::{
    EventStorageBytes, KeyringEvent, KeyringId, StoreId, VaultFormatDocument,
    VaultGenerationImage as Image, VaultGenerationMigrationError as Error,
    VaultGenerationRecordError, VaultGenerationStoreV1 as Store, VaultGenerationValueV1 as Value,
};
use crate::{ProjectionMigration, StoredVaultYaml};
use nook_auth2::{LocalKeyStore, LocalKeyStoreVersions};
use nook_event_log::KeyringEventMigration;
use serde::Deserialize;

enum Row {
    Preserve,
    Replace(Replacement),
}

enum Replacement {
    Record(Value),
    Projection(StoredVaultYaml),
}

struct StoreIsolationRequest {
    store: Store,
    candidate: VaultGenerationChange,
}

// Dispatch on wire type only. The owning decoder checks the actual version,
// duplicate fields, payload shape and protection parameters on the original.
#[derive(Deserialize)]
#[serde(untagged)]
enum Header {
    Numeric {
        #[serde(rename = "version")]
        _version: nook_app_common::ObjectVersion,
    },
    Tagged {
        #[serde(rename = "version")]
        _version: String,
    },
}

impl Replacement {
    fn apply(self, existing: &mut Value) {
        match self {
            Self::Record(value) => *existing = value,
            Self::Projection(document) => document.replace_projection(existing),
        }
    }
}

impl VaultGenerationChange {
    // Clone only on the first changed row. The original stays available to
    // verify the source has not changed before publication.
    fn into_candidate(self, original: &Image) -> Image {
        match self {
            Self::Converted(image) => image,
            Self::Preserved => Image {
                stores: original.stores.clone(),
            },
        }
    }
}

impl Image {
    pub(super) fn isolate_baseline(&self) -> Result<VaultGenerationChange, Error> {
        let vault = self.isolate_store(StoreIsolationRequest {
            store: Store::Vault,
            candidate: VaultGenerationChange::Preserved,
        })?;
        self.isolate_store(StoreIsolationRequest {
            store: Store::Events,
            candidate: vault,
        })
    }

    fn isolate_store(
        &self,
        request: StoreIsolationRequest,
    ) -> Result<VaultGenerationChange, Error> {
        let StoreIsolationRequest {
            store,
            mut candidate,
        } = request;
        for (key, value) in self.rows(store) {
            let Row::Replace(replacement) = value.isolate_row(store, key)? else {
                continue;
            };
            let mut image = candidate.into_candidate(self);
            let existing = image
                .stores
                .get_mut(&store)
                .and_then(|rows| rows.get_mut(key))
                .ok_or(Error::ImageMismatch)?;
            replacement.apply(existing);
            candidate = VaultGenerationChange::Converted(image);
        }
        Ok(candidate)
    }
}

impl Value {
    fn isolate_row(&self, store: Store, key: &str) -> Result<Row, Error> {
        let invalid = Error::InvalidRecord;
        match store {
            Store::Vault if key == "local_identity_keyring_v1" => {
                let raw = self.text()?;
                let header: Header =
                    serde_json::from_str(raw).map_err(VaultGenerationRecordError::from)?;
                match header {
                    Header::Tagged { .. } => Ok(Row::Preserve),
                    Header::Numeric { .. } => {
                        let store = LocalKeyStore::migrate_v3_6_0(raw)
                            .map_err(VaultGenerationRecordError::from)?;
                        let tagged = serde_json::to_string(&LocalKeyStoreVersions::from(store))
                            .map_err(VaultGenerationRecordError::Serialize)?;
                        Ok(Row::Replace(Replacement::Record(Self::Text(tagged))))
                    }
                }
            }
            Store::Vault => {
                let Some(id) = key.strip_prefix("vault:") else {
                    return Ok(Row::Preserve);
                };
                let store = StoreId::parse(id).map_err(VaultGenerationRecordError::Validation)?;
                match VaultFormatDocument::from(self.text()?)
                    .migrate_v1(&store)
                    .map_err(VaultGenerationRecordError::Projection)?
                {
                    ProjectionMigration::Current => Ok(Row::Preserve),
                    ProjectionMigration::Converted(document) => {
                        Ok(Row::Replace(Replacement::Projection(document)))
                    }
                }
            }
            Store::Events => {
                let Some(scope) = key.strip_prefix("identity_event:") else {
                    return Ok(Row::Preserve);
                };
                let (keyring, _) = scope.split_once(':').ok_or(invalid)?;
                let keyring =
                    KeyringId::parse(keyring).map_err(VaultGenerationRecordError::Validation)?;
                let bytes = EventStorageBytes::from(self.text()?.as_bytes().to_vec());
                match KeyringEvent::migrate_storage_bytes(&bytes, &keyring)
                    .map_err(VaultGenerationRecordError::from)?
                {
                    KeyringEventMigration::Current => Ok(Row::Preserve),
                    KeyringEventMigration::Migrated(event) => {
                        let bytes = event
                            .serialize_storage_yaml()
                            .map_err(VaultGenerationRecordError::from)?;
                        let yaml = String::from_utf8(bytes.into()).map_err(|error| {
                            VaultGenerationRecordError::EventText(error.utf8_error())
                        })?;
                        Ok(Row::Replace(Replacement::Record(Self::Text(yaml))))
                    }
                }
            }
            Store::Projections | Store::ProviderReceipts | Store::Outbox => Ok(Row::Preserve),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppId, VaultGenerationFormat, WrappedDeviceIdentity};
    use nook_app_common::ObjectVersion;
    use serde::Serialize;
    use std::collections::BTreeMap;
    use std::ptr;

    #[derive(Serialize)]
    struct HistoricalStore {
        version: ObjectVersion,
        entries: Vec<HistoricalEntry>,
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct HistoricalEntry {
        identity_id: KeyringId,
        app_id: AppId,
        wrapped_app_key: WrappedDeviceIdentity,
        signing_seed_envelope: crate::AgeArmoredCiphertext,
    }

    struct Baseline;

    impl Baseline {
        const STORE: &str = "local_identity_keyring_v1";
        const DOCUMENT: &str = "vault:store_SMypl8K0w9Y";
        const EVENT: &str =
            "identity_event:idn_abcdefghijk:sha256u:gz8dmegGa32h7CHt_iNCXfr5-eYB52gmnACQMZIK6u0";
        const YAML: &str = include_str!("../../../fixtures/generation/v3.6.0-projection.yaml");
        const SIGNED: &str =
            include_str!("../../../../nook-event-log/tests/fixtures/v3.6.0/identity-event.yaml");

        fn image(rows: Vec<(Store, &str, Value)>) -> Result<Image, Error> {
            let mut stores = Store::ALL
                .into_iter()
                .map(|store| (store, Vec::new()))
                .collect::<BTreeMap<_, _>>();
            for (store, key, value) in rows {
                stores
                    .entry(store)
                    .or_default()
                    .push((key.to_owned(), value));
            }
            Image::try_from(stores)
        }

        fn get<'a>(image: &'a Image, store: Store, name: &str) -> Result<&'a Value, Error> {
            image
                .rows(store)
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value)
                .ok_or(Error::InvalidRecord)
        }
    }

    #[test]
    fn historical_envelopes_convert_once_without_changing_signed_ids_or_floors()
    -> anyhow::Result<()> {
        let source = Baseline::image(vec![
            (
                Store::Vault,
                Baseline::DOCUMENT,
                Value::Text(Baseline::YAML.to_owned()),
            ),
            (
                Store::Events,
                Baseline::EVENT,
                Value::Text(Baseline::SIGNED.to_owned()),
            ),
            (Store::ProviderReceipts, "floor", Value::Bytes(vec![7, 9])),
        ])?;
        let plan = VaultGenerationFormat::Baseline.migration_to(VaultGenerationFormat::Isolated)?;
        assert!(source.validate_migration().is_err());
        plan.validate_source(&source)?;
        let isolated = plan.execute(&source)?;
        let candidate = isolated.candidate();
        candidate.validate_migration()?;
        assert!(ptr::eq(plan.execute(candidate)?.candidate(), candidate));
        for (store, key, original) in [
            (Store::Vault, Baseline::DOCUMENT, Baseline::YAML),
            (Store::Events, Baseline::EVENT, Baseline::SIGNED),
        ] {
            let source_unchanged = Baseline::get(&source, store, key)?.text()? == original;
            assert!(source_unchanged);
            let candidate_changed = Baseline::get(candidate, store, key)?.text()? != original;
            assert!(candidate_changed);
        }
        let receipt = Baseline::get(candidate, Store::ProviderReceipts, "floor")?;
        let receipt_preserved = receipt == &Value::Bytes(vec![7, 9]);
        assert!(receipt_preserved);
        Ok(())
    }

    #[test]
    fn archived_passkey_wrap_and_signing_seed_still_open_after_isolation() -> anyhow::Result<()> {
        let app = crate::AppKey::generate();
        let keyring = crate::KeyringDirectory::empty()
            .create_keyring(crate::KeyringCreation {
                label: "Protected",
                app_key: &app,
                member_label: crate::MemberLabelState::Unnamed,
            })
            .map_err(|rejected| rejected.cause)?;
        let setup = crate::DeviceKeyProtectionSetup::generate()?;
        let output = crate::WebAuthnPrfOutput::try_from(vec![9; 32])?;
        let wrapped = crate::DeviceIdentityProtection::from(&app.secret_string()).with_passkey(
            &crate::PasskeyProtectionInput {
                credential_id: &crate::WebAuthnCredentialId::try_from(vec![7; 32])?,
                user_handle: setup.user_handle(),
                prf_input: setup.prf_input(),
                prf_output: &output,
            },
        )?;
        let seed = "11".repeat(32);
        let store = HistoricalStore {
            version: ObjectVersion::new(1),
            entries: vec![HistoricalEntry {
                identity_id: keyring.keyring_id,
                app_id: app.app_id().clone(),
                wrapped_app_key: wrapped,
                signing_seed_envelope: app.seal_utf8(&seed)?,
            }],
        };
        let source = Baseline::image(vec![
            (
                Store::Vault,
                Baseline::STORE,
                Value::Text(serde_json::to_string(&store)?),
            ),
            (
                Store::Vault,
                "identity_directory_v1",
                Value::Text(keyring.directory.encode()?),
            ),
        ])?;
        let plan = VaultGenerationFormat::Baseline.migration_to(VaultGenerationFormat::Isolated)?;
        plan.validate_source(&source)?;
        let isolated = plan.execute(&source)?;
        let candidate = isolated.candidate();
        assert!(
            Baseline::get(&source, Store::Vault, Baseline::STORE)?
                .read_key_store()
                .is_err()
        );
        let current = Baseline::get(candidate, Store::Vault, Baseline::STORE)?.read_key_store()?;
        let [entry] = current.entries() else {
            anyhow::bail!("expected one migrated entry");
        };
        let material = entry
            .wrapped_app_key()
            .unlock_passkey(&crate::PasskeyIdentityUnlock {
                stored_device_id: entry.app_id(),
                prf_output: &output,
            })?;
        let unlocked = crate::AppKey::try_from(&material)?;
        assert_eq!(unlocked.app_id(), app.app_id());
        let seed_matches = entry.open_signing_seed(&unlocked)?.as_str() == seed;
        assert!(seed_matches);
        Ok(())
    }

    #[test]
    fn malformed_event_store_id_blocks_consent_and_execution() -> anyhow::Result<()> {
        let plan = VaultGenerationFormat::Baseline.migration_to(VaultGenerationFormat::Isolated)?;
        let source = Baseline::image(vec![(
            Store::Events,
            "event:store_requestvlt1 :sha256u:4qqou7VpmiFgS3pZvRqFNfS7M6nHIh9N5Je-rDX84Xo",
            Value::Text(
                include_str!("../../../fixtures/generation/v3.0.1-signed-genesis.yaml").to_owned(),
            ),
        )])?;
        for result in [
            plan.validate_source(&source),
            plan.execute(&source).map(drop),
        ] {
            assert!(matches!(
                result,
                Err(Error::Record(VaultGenerationRecordError::Validation(
                    crate::ValidationError::StoreIdInvalid
                )))
            ));
        }
        Ok(())
    }

    #[test]
    fn bad_event_id_and_unprotected_rows_block_consent_and_execution() -> anyhow::Result<()> {
        let plan = VaultGenerationFormat::Baseline.migration_to(VaultGenerationFormat::Isolated)?;
        for (store, name, raw) in [
            (
                Store::Events,
                "identity_event:idn_abcdefghijk:wrong",
                Baseline::SIGNED,
            ),
            (
                Store::Events,
                "identity_event: idn_abcdefghijk:sha256u:gz8dmegGa32h7CHt_iNCXfr5-eYB52gmnACQMZIK6u0",
                Baseline::SIGNED,
            ),
            (Store::Vault, "signing_seed", "rejected"),
        ] {
            let source = Baseline::image(vec![(store, name, Value::Text(raw.to_owned()))])?;
            assert!(matches!(
                plan.validate_source(&source),
                Err(Error::InvalidRecord)
            ));
            assert!(matches!(plan.execute(&source), Err(Error::InvalidRecord)));
        }
        Ok(())
    }
}
