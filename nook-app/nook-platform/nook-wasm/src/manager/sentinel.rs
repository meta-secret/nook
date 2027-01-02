//! Sentinel genesis and session-bound quorum unlock for the browser.
//!
//! Plaintext SLIP-0039 shares never cross the WASM boundary. Participants open
//! their local encrypted share inside Rust and return a signed response that is
//! session-bound and encrypted to the requester.

use crate::LoadedVaultUnlockRequest;
use crate::NookDatabase;
use crate::SentinelDbLoadSentinelGenesisShareDelivery;
use crate::SentinelDbSaveSentinelGenesisShareDelivery;
use crate::TypedInput;
use crate::manager::ManagerError;
use crate::storage::indexed_db::{SentinelFinalizationJournal, StoredSentinelShareDelivery};
use nook_core::AppId;
use nook_core::CheckedSentinelGenesisResponse;
use nook_core::SentinelGenesisPublicKeyAnnouncement;
use nook_core::VaultFormatDocument;
#[cfg(test)]
use nook_core::{CreateSentinelRootShareRecordsRequest, SentinelShareEnvelope};
use nook_core::{
    MultiDeviceError, SentinelConfiguration, SentinelGenesisPhase, SentinelPolicy,
    SentinelUnlockSigning, StoreId, VaultMetaState, VaultType,
};
use nook_core::{VaultContent, VaultContentMetadata};
use std::mem;
mod ceremony;
pub(in crate::manager) use ceremony::{GenesisCeremony, ShareInvitation, UnlockCeremony};
mod delivery;
mod genesis_finalization;
#[path = "sentinel_policy.rs"]
mod sentinel_policy;
mod unlock_finalization;

pub use delivery::NookSentinelStoredDeliveriesRequest;
pub(crate) use genesis_finalization::PendingSentinelGenesisFinalization;

#[cfg(test)]
use super::VaultCryptoState;
use super::{NookVaultManager, VaultNameState};
use crate::NookError;
use crate::conversion::LoadedVault;

use crate::{NookSentinelGenesisStatus, NookSentinelUnlockSessionStatus};
use serde::{Deserialize, Serialize};
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct StoredSentinelGenesisDelivery {
    request: nook_core::SentinelGenesisRequest,
    delivery: nook_core::SentinelGenesisShareDelivery,
}

impl StoredSentinelGenesisDelivery {
    pub(crate) fn validate_for_storage(
        store_id: &str,
        device_id: &str,
        json: &str,
    ) -> Result<(), NookError> {
        let stored: Self = serde_json::from_str(json)
            .map_err(|source| ManagerError::SentinelDelivery(source.into()))?;
        if stored.delivery.store_id.as_str() != store_id
            || stored.delivery.device_id.as_str() != device_id
        {
            return Err(MultiDeviceError::SentinelGenesisDeliveryRecipientMismatch.into());
        }
        stored.delivery.validate_for_storage(&stored.request)?;
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Start a provider-independent, public-only Sentinel genesis ceremony.
    #[wasm_bindgen]
    pub async fn start_sentinel_genesis(
        &mut self,
        args: &tsify::Ts<nook_core::StartSentinelGenesisArgs>,
    ) -> Result<NookSentinelGenesisStatus, crate::NookRejection> {
        let mut args = args.decode()?;

        let pending = NookDatabase::load_sentinel_genesis_finalization_pending().await;
        if let SentinelFinalizationJournal::Pending(_) =
            self.observe_sentinel_genesis_journal(pending)?
        {
            return Err(NookError::invariant(
                "A finalized Sentinel setup is awaiting durable completion; retry finalization first.",
            ).into());
        }
        args.label = args.label.trim().to_owned();
        self.assign_vault_name(&args.label);
        let identity = self.unlocked_app_key()?;
        let signing = self.ensure_signing_identity().await?;
        let session = args.start(&identity, &signing)?;
        self.sentinel_genesis = GenesisCeremony::from(session);
        Ok(self.sentinel_genesis_status())
    }

    /// Public pairing request rendered as QR/link/paste JSON by the web layer.
    #[wasm_bindgen]
    pub fn sentinel_genesis_request_json(&self) -> Result<String, crate::NookRejection> {
        let session = self.sentinel_genesis.roster()?;
        Ok(serde_json::to_string(session.request()).map_err(NookError::JsonEncoding)?)
    }

    /// Create this device's signed public-key announcement for local initiator
    /// key-prep display. Remote enrollment rejects these payloads; participants
    /// must respond to an owner-issued invitation instead.
    #[wasm_bindgen]
    pub async fn create_sentinel_genesis_public_key_announcement(
        &mut self,
        participant_label: String,
    ) -> Result<String, crate::NookRejection> {
        let identity = self.unlocked_app_key()?;
        let signing = self.ensure_signing_identity().await?;
        let announcement =
            SentinelGenesisPublicKeyAnnouncement::create(nook_core::SentinelGenesisResponder {
                identity: &identity,
                signing_key: signing.signing_key(),
                label: participant_label,
            })?;
        Ok(serde_json::to_string(&announcement).map_err(NookError::JsonEncoding)?)
    }

    /// Create this device's signed participant response. The exact request is
    /// retained in memory and later required to accept its returned share.
    #[wasm_bindgen]
    pub async fn respond_to_sentinel_genesis_request(
        &mut self,
        request_json: String,
        participant_label: String,
    ) -> Result<String, crate::NookRejection> {
        let request_json = (nook_core::SentinelGenesisLinkInput {
            input: &request_json,
        })
        .canonical_request()?;
        let request: nook_core::SentinelGenesisRequest =
            serde_json::from_str(&request_json).map_err(NookError::from)?;
        let identity = self.unlocked_app_key()?;
        let signing = self.ensure_signing_identity().await?;
        let response = request
            .prepare_response(nook_core::SentinelGenesisResponder {
                identity: &identity,
                signing_key: signing.signing_key(),
                label: participant_label,
            })
            .and_then(CheckedSentinelGenesisResponse::sign)?;
        let response_json = serde_json::to_string(&response).map_err(NookError::JsonEncoding)?;
        self.pending_sentinel_genesis_request = ShareInvitation::from(request);
        Ok(response_json)
    }

    /// Remember the initiator request so a later share delivery can be verified.
    #[wasm_bindgen]
    pub fn remember_sentinel_genesis_request(
        &mut self,
        request_json: &str,
    ) -> Result<(), crate::NookRejection> {
        let request_json = (nook_core::SentinelGenesisLinkInput {
            input: request_json,
        })
        .canonical_request()?;
        let request: nook_core::SentinelGenesisRequest =
            serde_json::from_str(&request_json).map_err(NookError::from)?;
        self.pending_sentinel_genesis_request = ShareInvitation::from(request);
        Ok(())
    }

    /// Verify and add a participant's session-bound response to the active roster.
    /// Standalone public-key announcements are rejected.
    #[wasm_bindgen]
    pub fn add_sentinel_genesis_participant_response(
        &mut self,
        response_json: &str,
        participant_label: &str,
    ) -> Result<NookSentinelGenesisStatus, crate::NookRejection> {
        self.sentinel_genesis.roster()?;
        let response_json = (nook_core::SentinelGenesisLinkInput {
            input: response_json,
        })
        .canonical_response()?;
        let GenesisCeremony::Roster(session) = mem::take(&mut self.sentinel_genesis) else {
            return Err(NookError::invariant("No Sentinel genesis ceremony is active.").into());
        };
        self.sentinel_genesis = match session.collect_payload(&response_json, participant_label) {
            Ok(session) => GenesisCeremony::from(session),
            Err(rejected) => {
                let (session, error) = <(_, _)>::from(rejected);
                self.sentinel_genesis = GenesisCeremony::from(session);
                return Err(error.into());
            }
        };
        Ok(self.sentinel_genesis_status())
    }

    #[wasm_bindgen]
    pub fn sentinel_genesis_status(&self) -> NookSentinelGenesisStatus {
        NookSentinelGenesisStatus::from(&self.sentinel_genesis)
    }

    #[wasm_bindgen(getter, js_name = sentinelGenesisPhase)]
    pub fn sentinel_genesis_phase(&self) -> nook_core::SentinelGenesisPhase {
        SentinelGenesisPhase::from(&self.sentinel_genesis)
    }

    /// Record browser delivery completion after the host has activated the new
    /// vault and refreshed its local catalog.
    #[wasm_bindgen]
    pub fn complete_sentinel_genesis_delivery(
        &mut self,
    ) -> Result<nook_core::SentinelGenesisPhase, crate::NookRejection> {
        let phase = self
            .sentinel_genesis_phase()
            .complete_delivery()
            .map_err(NookError::from)?;
        self.sentinel_genesis = GenesisCeremony::Complete;
        Ok(phase)
    }

    /// Start a signed, session-bound quorum unlock request. No opened share is
    /// returned to JavaScript.
    #[wasm_bindgen]
    pub async fn start_sentinel_unlock(
        &mut self,
    ) -> Result<NookSentinelUnlockSessionStatus, crate::NookRejection> {
        let identity = self.unlocked_app_key()?;
        let signing = self.ensure_signing_identity().await?;
        let policy = SentinelPolicy::try_from(self.vault.architecture.sentinel)?;
        let store_id = StoreId::parse(&self.vault.store_id)?;
        let records = self.stored_records_snapshot()?;
        let mut session = signing.start_sentinel_unlock(
            store_id,
            nook_core::SentinelUnlockPolicy {
                threshold: policy.threshold,
                required_participants: policy.required_participants,
            },
            &records,
            &identity,
        )?;
        if records.iter().any(|record| {
            record.key.as_str() == AppId::sentinel_share_record_key(identity.app_id())
        }) {
            let request = session.request();
            let own_response = signing.respond_to_sentinel_unlock_request(
                request,
                &records,
                &identity,
                &nook_core::DeviceSigningPublicKey::from(&signing),
            )?;
            session = session.collect(own_response).map_err(|rejected| {
                let (_, error) = <(_, _)>::from(rejected);
                error
            })?;
        }
        self.sentinel_unlock = UnlockCeremony::from(session);
        self.sentinel_unlock_session_status()
    }

    #[wasm_bindgen]
    pub fn sentinel_unlock_request_json(&self) -> Result<String, crate::NookRejection> {
        let session = self.sentinel_unlock.session()?;
        Ok(serde_json::to_string(&session.request()).map_err(NookError::JsonEncoding)?)
    }

    /// Open this participant's local share only inside Rust and return an opaque
    /// response encrypted to the requester and bound to its signed challenge.
    #[wasm_bindgen]
    pub async fn respond_to_sentinel_unlock_request(
        &mut self,
        request_json: String,
    ) -> Result<String, crate::NookRejection> {
        let request: nook_core::SentinelUnlockRequest =
            serde_json::from_str(&request_json).map_err(NookError::from)?;
        let identity = self.unlocked_app_key()?;
        if request.store_id.as_str() != self.vault.store_id {
            return Err(MultiDeviceError::InvalidSentinelUnlockSession.into());
        }
        let signing = self.ensure_signing_identity().await?;
        let records = self.stored_records_snapshot()?;
        let authorized_signing_key = if let Some(participant) = self
            .vault
            .meta
            .sentinel_participants
            .get(&request.requester_device_id)
            .filter(|participant| {
                participant.encryption_public_key == request.requester_encryption_public_key
            }) {
            participant.signing_public_key.clone()
        } else {
            let stored_json = match NookDatabase::load_sentinel_genesis_share_delivery(
                SentinelDbLoadSentinelGenesisShareDelivery {
                    store_id: request.store_id.as_str(),
                    device_id: identity.app_id().as_str(),
                },
            )
            .await?
            {
                StoredSentinelShareDelivery::Delivered(raw) => raw,
                StoredSentinelShareDelivery::NotDelivered => {
                    return Err(MultiDeviceError::InvalidSentinelUnlockPayload(
                        nook_auth2::SentinelPayloadError::Invalid,
                    )
                    .into());
                }
            };
            let stored: StoredSentinelGenesisDelivery =
                serde_json::from_str(&stored_json).map_err(NookError::from)?;
            stored
                .delivery
                .check(&nook_core::SentinelGenesisDeliveryRecipient {
                    expected_request: &stored.request,
                    identity: &identity,
                })
                .and_then(nook_core::StoredSecretRecord::try_from)
                .map_err(ManagerError::SentinelUnlock)?;
            if stored.request.initiator_device_id != request.requester_device_id
                || stored.delivery.store_id != request.store_id
                || stored.delivery.policy.threshold != request.policy.threshold
                || stored.delivery.policy.participant_count != request.policy.required_participants
            {
                return Err(MultiDeviceError::InvalidSentinelUnlockPayload(
                    nook_auth2::SentinelPayloadError::Invalid,
                )
                .into());
            }
            stored.request.initiator_signing_public_key
        };
        let response = signing.respond_to_sentinel_unlock_request(
            request,
            &records,
            &identity,
            &authorized_signing_key,
        )?;
        Ok(serde_json::to_string(&response).map_err(NookError::JsonEncoding)?)
    }

    #[wasm_bindgen]
    pub fn add_sentinel_unlock_response(
        &mut self,
        response_json: &str,
    ) -> Result<NookSentinelUnlockSessionStatus, crate::NookRejection> {
        let response: nook_core::SentinelUnlockResponse =
            serde_json::from_str(response_json).map_err(NookError::from)?;
        let session = self.take_sentinel_unlock()?;
        self.sentinel_unlock = match session.collect(response) {
            Ok(session) => UnlockCeremony::from(session),
            Err(rejected) => {
                let (session, error) = <(_, _)>::from(rejected);
                self.sentinel_unlock = UnlockCeremony::from(session);
                return Err(error.into());
            }
        };
        self.sentinel_unlock_session_status()
    }

    #[wasm_bindgen]
    pub fn sentinel_unlock_session_status(
        &self,
    ) -> Result<NookSentinelUnlockSessionStatus, crate::NookRejection> {
        match &self.sentinel_unlock {
            UnlockCeremony::Collecting(session) => {
                NookSentinelUnlockSessionStatus::try_from(session.status()).map_err(Into::into)
            }
            UnlockCeremony::Inactive => Ok(NookSentinelUnlockSessionStatus::inactive()),
        }
    }

    /// Verify this participant's returned share against the exact request it
    /// answered, then persist the encrypted delivery without a sync provider.
    #[wasm_bindgen]
    pub async fn accept_sentinel_genesis_share_delivery(
        &mut self,
        delivery_json: String,
    ) -> Result<String, crate::NookRejection> {
        let delivery: nook_core::SentinelGenesisShareDelivery =
            serde_json::from_str(&delivery_json).map_err(NookError::from)?;
        let request = self.pending_sentinel_genesis_request.request()?.clone();
        let identity = self.unlocked_app_key()?;
        let record = delivery
            .check(&nook_core::SentinelGenesisDeliveryRecipient {
                expected_request: &request,
                identity: &identity,
            })
            .and_then(nook_core::StoredSecretRecord::try_from)?;
        let stored = StoredSentinelGenesisDelivery {
            request,
            delivery: delivery.clone(),
        };
        let stored_json = serde_json::to_string(&stored).map_err(NookError::JsonEncoding)?;
        NookDatabase::save_sentinel_genesis_share_delivery(
            SentinelDbSaveSentinelGenesisShareDelivery {
                store_id: delivery.store_id.as_str(),
                device_id: identity.app_id().as_str(),
                delivery_json: &stored_json,
            },
        )
        .await?;

        self.install_accepted_sentinel_delivery(&delivery, &record)?;
        self.pending_sentinel_genesis_request = ShareInvitation::Absent;
        Ok(serde_json::to_string(&record).map_err(NookError::JsonEncoding)?)
    }
}

impl NookVaultManager {
    /// Load vault content for sentinel only when session keys already exist;
    /// otherwise fail closed with ceremony-required.
    pub(in crate::manager) fn load_stored_vault_or_sentinel_ceremony(
        &self,
        content: &str,
        identity: &nook_core::AppKey,
    ) -> Result<LoadedVault, NookError> {
        let architecture = VaultFormatDocument::from(content).architecture()?;
        if architecture.vault_type == VaultType::Sentinel {
            let super::VaultCryptoState::Unlocked(session) = &self.vault.crypto else {
                return Err(MultiDeviceError::SentinelCeremonyRequired.into());
            };
            let keys = session.keys();
            // Session already holds reconstructed keys — hydrate records without
            // resolving auth envelopes.

            let stored_records = VaultFormatDocument::from(content).read_records()?;
            let meta = VaultMetaState::try_from(stored_records.as_slice())?;
            return Ok(LoadedVault {
                meta,
                secrets_key: keys.secrets_key.clone(),
                members_key: keys.members_key.clone(),
            });
        }
        LoadedVault::unlock(LoadedVaultUnlockRequest { content, identity })
    }

    /// Hydrate architecture + encrypted share meta without vault keys so the
    /// browser can open a local contribution and run the ceremony UI.
    pub(in crate::manager) fn prepare_sentinel_ceremony_session(
        &mut self,
        content: &str,
    ) -> Result<(), NookError> {
        let stored_records = VaultFormatDocument::from(content).read_records()?;
        let meta = VaultMetaState::try_from(stored_records.as_slice())?;
        let metadata = VaultContentMetadata::try_from(VaultContent::from(content))?;
        self.application
            .validate_session_access(metadata.architecture.vault_type)?;
        let mut architecture = metadata.architecture;
        if let SentinelConfiguration::Enabled(policy) =
            nook_core::SentinelPolicy::from_share_records(&meta)?
        {
            architecture.vault_type = VaultType::Sentinel;
            architecture.sentinel = SentinelConfiguration::Enabled(policy);
        }
        if architecture.vault_type != VaultType::Sentinel {
            return Err(MultiDeviceError::InvalidSentinelThreshold(
                nook_auth2::SentinelThresholdError::Policy,
            )
            .into());
        }
        self.vault.store_id = metadata.store_id;
        self.vault.vault_name = VaultNameState::Named(metadata.vault_name);
        self.vault.vault_version = metadata.version.into();
        self.vault.architecture = architecture;
        self.vault.meta = meta;
        self.clear_vault_keys();
        self.vault.last_synced_content = content.to_owned();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(test)]
    use nook_core::VaultKeys;
    #[cfg(test)]
    use nook_core::VaultNameRef;
    #[cfg(test)]
    use nook_core::VaultRecordSet;
    #[cfg(test)]
    use nook_core::VaultStoreIdentityRef;
    #[cfg(test)]
    use nook_core::VaultVersionWrite;
    use nook_core::{AppKey, DeviceMode, VaultArchitecture};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn persisted_delivery_failures_preserve_safe_json_causes_only() -> anyhow::Result<()> {
        use std::error::Error;

        let rejected = "TEST-ONLY-private-field";
        for (json, safe_syntax) in [(r#"{"TEST-ONLY-private-field":0}"#, false), ("{", true)] {
            let Err(error) =
                StoredSentinelGenesisDelivery::validate_for_storage("store", "device", json)
            else {
                anyhow::bail!("invalid stored delivery accepted");
            };
            let cause = error
                .source()
                .and_then(|cause| cause.source())
                .and_then(|cause| cause.downcast_ref::<nook_core::JsonInputError>())
                .ok_or_else(|| anyhow::anyhow!("missing stored delivery decoding cause"))?;
            assert_eq!(
                cause
                    .source()
                    .is_some_and(|source| source.is::<serde_json::Error>()),
                safe_syntax
            );
            assert_eq!(
                error.to_string(),
                "Database error: Invalid Sentinel delivery."
            );
            let mut chain: Option<&dyn Error> = Some(&error);
            while let Some(cause) = chain {
                assert!(!format!("{cause} {cause:?}").contains(rejected));
                chain = cause.source();
            }
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn invalid_share_version_preserves_ceremony_session() -> anyhow::Result<()> {
        let (_, yaml) = sentinel_yaml("store_AAAAAAAAAAA")?;
        let invalid = yaml.replacen("\"version\":2", "\"version\":3", 1);
        assert_ne!(invalid, yaml);

        let mut manager = NookVaultManager::new();
        manager.vault.store_id = "unchanged".to_owned();
        match manager.prepare_sentinel_ceremony_session(&invalid) {
            Err(_) => {}
            Ok(()) => return Err(anyhow::anyhow!("invalid share must be rejected")),
        }
        assert_eq!(manager.vault.store_id, "unchanged");
        assert!(manager.vault.meta.is_empty());
        Ok(())
    }

    fn sentinel_yaml(store_id: &'static str) -> anyhow::Result<(VaultKeys, String)> {
        let participants = [AppKey::generate(), AppKey::generate()];
        let (keys, records) = SentinelShareEnvelope::create_sentinel_root_share_records(
            CreateSentinelRootShareRecordsRequest {
                participants: &participants,
                threshold: 2.into(),
            },
        )?;
        let architecture = VaultArchitecture::sentinel_personal(
            DeviceMode::Standard,
            nook_core::SentinelPolicy {
                threshold: 2.into(),
                required_participants: 2.into(),
                ready_participants: 2.into(),
            },
        );
        let yaml = VaultRecordSet::serialize_yaml_with_name_architecture(
            &records,
            VaultStoreIdentityRef::Assigned(store_id),
            VaultNameRef::Unnamed,
            VaultVersionWrite::Initial,
            &architecture,
        )?
        .into_inner();
        Ok((keys, yaml))
    }

    #[wasm_bindgen_test]
    fn prepare_sentinel_ceremony_session_hydrates_valid_share_metadata() -> anyhow::Result<()> {
        let (_, yaml) = sentinel_yaml("store_prepare0001")?;
        let mut manager = NookVaultManager::new();

        manager.prepare_sentinel_ceremony_session(&yaml)?;

        assert_eq!(manager.vault.store_id, "store_prepare0001");
        assert_eq!(manager.vault.meta.sentinel_shares.len(), 2);
        assert_eq!(manager.vault.architecture.vault_type, VaultType::Sentinel);
        assert!(manager.vault.crypto.keys().is_err());
        assert!(matches!(manager.vault.crypto, VaultCryptoState::Locked));
        assert_eq!(manager.vault.last_synced_content, yaml);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn prepare_sentinel_ceremony_session_rejects_non_sentinel_architecture() -> anyhow::Result<()> {
        let yaml = VaultRecordSet::serialize_yaml_with_name_architecture(
            &[],
            VaultStoreIdentityRef::Assigned("store_simple_arch"),
            VaultNameRef::Unnamed,
            VaultVersionWrite::Initial,
            &VaultArchitecture::default(),
        )?
        .into_inner();
        let mut manager = NookVaultManager::new();

        assert!(matches!(
            manager.prepare_sentinel_ceremony_session(&yaml),
            Err(NookError::MultiDevice(
                MultiDeviceError::InvalidSentinelThreshold(
                    nook_auth2::SentinelThresholdError::Policy
                )
            ))
        ));
        assert!(manager.vault.store_id.is_empty());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn loading_sentinel_content_requires_cached_keys_then_hydrates_with_them() -> anyhow::Result<()>
    {
        let (keys, yaml) = sentinel_yaml("store_loadcache01")?;
        let identity = AppKey::generate();
        let mut manager = NookVaultManager::new();

        assert!(matches!(
            manager.load_stored_vault_or_sentinel_ceremony(&yaml, &identity),
            Err(NookError::MultiDevice(
                MultiDeviceError::SentinelCeremonyRequired
            ))
        ));

        manager.apply_vault_keys(keys)?;
        let loaded = manager.load_stored_vault_or_sentinel_ceremony(&yaml, &identity)?;
        assert_eq!(loaded.secrets_key, manager.vault.crypto.keys()?.secrets_key);
        assert_eq!(loaded.members_key, manager.vault.crypto.keys()?.members_key);
        assert_eq!(loaded.meta.sentinel_shares.len(), 2);
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use nook_core::AuthProvidersSnapshot;
    #[cfg(test)]
    use nook_core::SentinelShareVersion;
    use nook_core::{
        AgeArmoredCiphertext, AppId, AppKey, SentinelVaultUnlockState, SigningIdentity,
    };
    use tsify::Tsify;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn genesis_status_and_inactive_unlock_are_projected() -> anyhow::Result<()> {
        let identity = AppKey::generate();
        let (signing, _) = SigningIdentity::generate()?;
        let session = nook_core::StartSentinelGenesisArgs {
            label: "Initiator".to_owned(),
            participant_count: 3.into(),
            threshold: 2.into(),
        }
        .start(&identity, &signing)?;
        let mut manager = NookVaultManager::new();
        assert_eq!(
            manager.sentinel_genesis_status().phase(),
            SentinelGenesisPhase::Inactive
        );
        manager.sentinel_genesis = GenesisCeremony::from(session);
        assert_eq!(
            manager.sentinel_genesis_status().phase(),
            SentinelGenesisPhase::CollectingParticipants
        );
        assert_eq!(manager.sentinel_genesis_status().participants().len(), 1);
        assert!(manager.vault.store_id.is_empty());
        assert_eq!(
            manager.sentinel_unlock_status(),
            SentinelVaultUnlockState::NotSentinel
        );
        assert!(
            !crate::test_fixtures::WasmFixture::js(manager.sentinel_unlock_session_status())?
                .active()
        );
        assert!(
            !crate::test_fixtures::WasmFixture::js(manager.sentinel_genesis_request_json())?
                .is_empty()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn share_policy_inference_and_unlock_states_are_fail_closed() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.vault.meta.sentinel_shares.insert(
            AppId::parse("0123456789abcdef")?,
            nook_core::SentinelShareEnvelope {
                version: SentinelShareVersion::CURRENT,
                threshold: 3.into(),
                required_participants: 5.into(),
                share_index: 1.into(),
                ciphertext: AgeArmoredCiphertext::from_trusted("encrypted".to_owned()),
            },
        );
        manager.vault.meta.sentinel_shares.insert(
            AppId::parse("fedcba9876543210")?,
            nook_core::SentinelShareEnvelope {
                version: SentinelShareVersion::CURRENT,
                threshold: 3.into(),
                required_participants: 5.into(),
                share_index: 2.into(),
                ciphertext: AgeArmoredCiphertext::from_trusted("encrypted".to_owned()),
            },
        );
        manager.ensure_sentinel_architecture_from_shares()?;
        let policy = SentinelPolicy::try_from(manager.vault.architecture.sentinel)?;
        assert_eq!(u8::from(policy.threshold), 3);
        assert_eq!(u8::from(policy.required_participants), 5);
        assert_eq!(u8::from(policy.ready_participants), 2);
        assert_eq!(
            manager.sentinel_unlock_status(),
            SentinelVaultUnlockState::CeremonyRequired
        );

        manager
            .vault
            .meta
            .sentinel_shares
            .remove(&AppId::parse("fedcba9876543210")?);
        assert_eq!(manager.vault.meta.sentinel_shares.len(), 1);
        assert_eq!(
            manager.sentinel_unlock_status(),
            SentinelVaultUnlockState::CeremonyRequired
        );
        manager.vault.meta.sentinel_shares.clear();
        assert_eq!(
            manager.sentinel_unlock_status(),
            SentinelVaultUnlockState::AwaitingShares
        );
        manager.apply_vault_keys(nook_core::VaultKeys::generate()?)?;
        assert_eq!(
            manager.sentinel_unlock_status(),
            SentinelVaultUnlockState::Unlocked
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn invalid_share_policy_does_not_enable_sentinel_architecture() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        manager.vault.meta.sentinel_shares.insert(
            AppId::parse("0123456789abcdef")?,
            nook_core::SentinelShareEnvelope {
                version: SentinelShareVersion::CURRENT,
                threshold: 2.into(),
                required_participants: 17.into(),
                share_index: 1.into(),
                ciphertext: AgeArmoredCiphertext::from_trusted("encrypted".to_owned()),
            },
        );
        assert!(manager.ensure_sentinel_architecture_from_shares().is_err());
        assert_eq!(manager.vault.architecture.vault_type, VaultType::Simple);
        assert_eq!(
            manager.vault.architecture.sentinel,
            SentinelConfiguration::Disabled
        );
        assert_eq!(
            manager.sentinel_unlock_status(),
            SentinelVaultUnlockState::CeremonyRequired
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn ceremony_projection_and_delivery_completion_are_fail_closed()
    -> Result<(), crate::NookRejection> {
        let identity = AppKey::generate();
        let (signing, _) = SigningIdentity::generate()?;
        let session = nook_core::StartSentinelGenesisArgs {
            label: "Initiator".to_owned(),
            participant_count: 2.into(),
            threshold: 2.into(),
        }
        .start(&identity, &signing)?;
        let mut manager = NookVaultManager::new();
        manager.sentinel_genesis = GenesisCeremony::from(session);
        assert!(!manager.sentinel_genesis_request_json()?.is_empty());
        assert!(manager.complete_sentinel_genesis_delivery().is_err());
        manager.sentinel_genesis = GenesisCeremony::DeliveringShares;
        assert_eq!(
            manager.complete_sentinel_genesis_delivery()?,
            SentinelGenesisPhase::Complete
        );
        assert_eq!(
            manager.sentinel_genesis_phase(),
            SentinelGenesisPhase::Complete
        );
        assert!(manager.sentinel_genesis_request_json().is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn malformed_ceremony_payloads_do_not_discard_active_sessions() -> Result<(), NookError> {
        let identity = AppKey::generate();
        let (signing, _) = SigningIdentity::generate()?;
        let session = nook_core::StartSentinelGenesisArgs {
            label: "Initiator".to_owned(),
            participant_count: 2.into(),
            threshold: 2.into(),
        }
        .start(&identity, &signing)?;
        let mut manager = NookVaultManager::new();
        manager.sentinel_genesis = GenesisCeremony::from(session);
        assert!(
            manager
                .add_sentinel_genesis_participant_response("{}", "Participant")
                .is_err()
        );
        assert!(manager.sentinel_genesis_request_json().is_ok());
        assert!(
            manager
                .remember_sentinel_genesis_request("not json")
                .is_err()
        );
        assert!(manager.sentinel_genesis_request_json().is_ok());
        assert!(
            manager
                .create_sentinel_onboarding_package(
                    "{}",
                    "{}",
                    &AuthProvidersSnapshot::default().into_ts()?
                )
                .is_err()
        );
        Ok(())
    }
}
