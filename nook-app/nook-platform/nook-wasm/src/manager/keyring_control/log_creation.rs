//! Create the replicated keyring control log, or bind a new installation to
//! the keyring an enrollment code invites it into.

use crate::TypedOutput;
use nook_core::{
    KeyringControlLog, KeyringControlOperation, KeyringControlState, KeyringEvent,
    KeyringEventInsertStatus, KeyringEventSigning, KeyringGenesisRequest, KeyringId,
    KeyringInvitationBinding, KeyringJoinKey, KeyringMemberKind, KeyringPublicName,
    LocalKeyringLog, MultiDeviceError, PublicKeyringLabel,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::manager::NookVaultManager;
use crate::storage::keyring::LocalKeyStoreDbRebindLocalKeyring;
use crate::storage::keyring_log::{KeyringLogCreationWrite, KeyringLogOrigin, KeyringLogWrite};
use crate::{NookDatabase, NookError};

/// Result of making sure the current keyring has a control log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum NookKeyringLogEnsureOutcome {
    Existing,
    Created,
}

struct KeyringLogCreation<'a> {
    keyring_id: &'a KeyringId,
    public_name: KeyringPublicName,
}

impl NookVaultManager {
    /// Sign operations as this installation and persist the event locally.
    /// The event must apply: an unauthorized append is an error, never a
    /// silently quarantined local write.
    pub(in crate::manager) async fn append_keyring_operations(
        &mut self,
        operations: Vec<KeyringControlOperation>,
    ) -> Result<KeyringControlState, NookError> {
        let app_key = self.unlocked_app_key()?;
        let keyring_id = Self::current_keyring_id(&app_key).await?;
        let log = NookDatabase::load_keyring_log(&keyring_id).await?;
        let signing = self.ensure_signing_identity().await?;
        let created_at = Self::keyring_event_time()?;
        let event = log.build_append(
            operations,
            &KeyringEventSigning {
                signing_key: signing.signing_key(),
                created_at: &created_at,
            },
        )?;
        let event =
            match event.body.operations.iter().find(|operation| {
                matches!(operation, KeyringControlOperation::VaultRegistered { .. })
            }) {
                Some(_) => match (super::SiteObservation {
                    device: &self.device,
                    signer: &signing,
                })
                .observe()
                {
                    super::CreationSite::Website(evidence) => {
                        evidence.register(nook_core::VaultRegistrationEvidence {
                            event,
                            state: &KeyringControlState::project(&log)?,
                        })?
                    }
                    super::CreationSite::Unavailable => event,
                },
                None => event,
            };
        let event_id = event.id()?;
        let bytes = event.serialize_storage_yaml()?;
        let inserted = log.insert(event).map_err(|rejection| rejection.cause)?;
        if inserted.status != KeyringEventInsertStatus::Applied {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::KeyringEventNotApplied,
            ));
        }
        NookDatabase::save_keyring_events(KeyringLogWrite {
            keyring_id: &keyring_id,
            events: &[(event_id, bytes)],
        })
        .await?;
        let state = KeyringControlState::project(&inserted.log)?;
        Self::apply_keyring_state_locally(&app_key, &state).await?;
        Ok(state)
    }

    /// Whether the app key's local keyring already has a control log.
    pub(in crate::manager) async fn local_keyring_log(
        app_key: &nook_core::AppKey,
    ) -> Result<LocalKeyringLog, NookError> {
        let local = Self::current_keyring_id(app_key).await?;
        Ok(
            if NookDatabase::load_keyring_log(&local).await?.is_empty() {
                LocalKeyringLog::Empty
            } else {
                LocalKeyringLog::Replicated
            },
        )
    }

    /// Sign the founder genesis for a keyring that has no log yet. Vaults
    /// join the log as they are opened here; other apps join by request.
    async fn create_keyring_log(
        &mut self,
        request: KeyringLogCreation<'_>,
    ) -> Result<(), NookError> {
        let KeyringLogCreation {
            keyring_id,
            public_name,
        } = request;
        let app_key = self.unlocked_app_key()?;
        let founder = self.own_keyring_member_keys(&app_key).await?;
        let signing = self.ensure_signing_identity().await?;
        let created_at = Self::keyring_event_time()?;
        let sign = || KeyringEventSigning {
            signing_key: signing.signing_key(),
            created_at: &created_at,
        };
        let genesis = KeyringEvent::genesis(KeyringGenesisRequest {
            keyring_id,
            founder,
            signing: sign(),
        })?;
        let genesis = match (super::SiteObservation {
            device: &self.device,
            signer: &signing,
        })
        .observe()
        {
            super::CreationSite::Website(evidence) => evidence.record(genesis)?,
            super::CreationSite::Unavailable => genesis,
        };
        let mut log = KeyringControlLog::from(keyring_id.clone())
            .insert(genesis)
            .map_err(|rejection| rejection.cause)?
            .log;
        if let KeyringPublicName::Published(name) = &public_name {
            let event = log.build_append(
                vec![KeyringControlOperation::KeyringPublicNameSet { name: name.clone() }],
                &sign(),
            )?;
            let inserted = log.insert(event).map_err(|rejection| rejection.cause)?;
            if inserted.status != KeyringEventInsertStatus::Applied {
                return Err(NookError::Precondition(
                    nook_core::EnginePrecondition::KeyringEventNotApplied,
                ));
            }
            log = inserted.log;
        }
        let state = KeyringControlState::project(&log)?;
        let origin = match &public_name {
            KeyringPublicName::Unpublished => KeyringLogOrigin::Unnamed,
            KeyringPublicName::Published(label) => KeyringLogOrigin::ExplicitName {
                app_key: &app_key,
                label,
            },
        };
        NookDatabase::create_keyring_events(KeyringLogCreationWrite {
            origin,
            write: KeyringLogWrite {
                keyring_id,
                events: &log.storage_bytes()?,
            },
        })
        .await?;
        Self::apply_keyring_state_locally(&app_key, &state).await
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Create the keyring's control log when this keyring has none yet.
    #[wasm_bindgen]
    pub async fn ensure_keyring_control_log(
        &mut self,
    ) -> Result<tsify::Ts<NookKeyringLogEnsureOutcome>, crate::NookRejection> {
        let app_key = self.unlocked_app_key()?;
        let keyring_id = Self::current_keyring_id(&app_key).await?;
        let outcome = if NookDatabase::load_keyring_log(&keyring_id)
            .await?
            .is_empty()
        {
            self.create_keyring_log(KeyringLogCreation {
                keyring_id: &keyring_id,
                public_name: KeyringPublicName::Unpublished,
            })
            .await?;
            NookKeyringLogEnsureOutcome::Created
        } else {
            NookKeyringLogEnsureOutcome::Existing
        };
        Ok(outcome.encode()?)
    }

    /// Bind a freshly protected local keyring to the keyring an enrollment
    /// code invites it into, under the name the code carried. A local keyring
    /// that already belongs to a keyring refuses: another keyring joins
    /// with its own app key.
    #[wasm_bindgen]
    pub async fn bind_local_keyring_to_invitation(
        &mut self,
        keyring_id: String,
        keyring_label: String,
    ) -> Result<(), crate::NookRejection> {
        let invited = KeyringId::parse(&keyring_id)?;
        let app_key = self.unlocked_app_key()?;
        let local_log = Self::local_keyring_log(&app_key).await?;
        let binding = KeyringJoinKey {
            directory: &NookDatabase::load_keyring_directory().await?,
            app_key: &app_key,
            invited: &invited,
            local_log,
        }
        .invite_binding()?;
        let KeyringInvitationBinding::Adopt { local_keyring_id } = binding else {
            return Ok(());
        };
        NookDatabase::rebind_local_keyring(LocalKeyStoreDbRebindLocalKeyring {
            local_keyring_id: &local_keyring_id,
            replicated_keyring_id: &invited,
            label: nook_core::AdoptedKeyringLabel::Invited(&keyring_label),
        })
        .await?;
        Ok(())
    }

    /// Explicitly found and name this browser's fresh keyring. Retrying the
    /// same committed name is a no-op for the log.
    #[wasm_bindgen]
    pub async fn name_fresh_keyring(&mut self, label: String) -> Result<(), crate::NookRejection> {
        let label = PublicKeyringLabel::parse(&label).map_err(NookError::from)?;
        let app_key = self.unlocked_app_key()?;
        let keyring_id = Self::current_keyring_id(&app_key).await?;
        let log = NookDatabase::load_keyring_log(&keyring_id).await?;
        if log.is_empty() {
            self.create_keyring_log(KeyringLogCreation {
                keyring_id: &keyring_id,
                public_name: KeyringPublicName::Published(label),
            })
            .await?;
        } else {
            let state = KeyringControlState::project(&log)?;
            match (&state.public_name, state.member(app_key.app_id())) {
                (KeyringPublicName::Published(name), Some(member))
                    if name == &label && matches!(member.kind, KeyringMemberKind::App { .. }) =>
                {
                    Self::apply_keyring_state_locally(&app_key, &state).await?;
                }
                _ => {
                    return Err(NookDatabase::map_domain_error(
                        MultiDeviceError::KeyringAlreadyInUse {
                            keyring_id: keyring_id.to_string(),
                        },
                    )
                    .into());
                }
            }
        }
        Ok(())
    }

    /// Explicitly publish a new display name for the unlocked current keyring.
    #[wasm_bindgen]
    pub async fn rename_keyring(&mut self, label: String) -> Result<(), crate::NookRejection> {
        let name = PublicKeyringLabel::parse(&label).map_err(NookError::from)?;
        self.append_keyring_operations(vec![KeyringControlOperation::KeyringPublicNameSet {
            name,
        }])
        .await?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::test_fixtures::WasmFixture;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    async fn assert_setup_state(expected: crate::NookKeyringSetupState) -> anyhow::Result<()> {
        let locked = WasmFixture::js(crate::load_keyring_directory_snapshot().await)?;
        assert_eq!(locked.length(), 1);
        assert_eq!(WasmFixture::js(locked.keyring(0))?.setup_state(), expected);
        let selected = WasmFixture::js(crate::load_keyring_snapshot().await)?;
        assert_eq!(
            WasmFixture::js(selected.snapshot())?.setup_state(),
            expected
        );
        Ok(())
    }

    async fn keyring_label() -> anyhow::Result<String> {
        Ok(NookDatabase::load_keyring_directory()
            .await?
            .selected()?
            .label
            .clone())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn a_fresh_keyring_takes_its_name_until_its_log_exists() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        assert_setup_state(crate::NookKeyringSetupState::Provisional).await?;
        // A blank name is refused and changes nothing.
        let before = keyring_label().await?;
        assert!(manager.name_fresh_keyring("   ".to_owned()).await.is_err());
        assert_eq!(keyring_label().await?, before);

        // The key's own keyring exists here, so it carries the name now.
        WasmFixture::js(manager.name_fresh_keyring(" Solo ".to_owned()).await)?;
        assert_setup_state(crate::NookKeyringSetupState::Established).await?;
        assert_eq!(keyring_label().await?, "Solo");
        let app_key = manager.unlocked_app_key()?;
        let keyring_id = NookVaultManager::current_keyring_id(&app_key).await?;
        let named = NookDatabase::load_keyring_log(&keyring_id).await?;
        assert_eq!(
            KeyringControlState::project(&named)?.public_name,
            KeyringPublicName::Published(PublicKeyringLabel::parse("Solo")?)
        );
        let original = named.storage_bytes()?;
        assert_eq!(original.len(), 2);
        WasmFixture::js(manager.name_fresh_keyring("Solo".to_owned()).await)?;
        assert_eq!(
            NookDatabase::load_keyring_log(&keyring_id)
                .await?
                .storage_bytes()?,
            original
        );

        // Once its control log exists, the keyring keeps its name.
        WasmFixture::js(manager.ensure_keyring_control_log().await)?;
        assert!(
            manager
                .name_fresh_keyring("Other".to_owned())
                .await
                .is_err()
        );
        assert_eq!(keyring_label().await?, "Solo");
        let stale = KeyringControlState::project(&named)?;
        WasmFixture::js(manager.rename_keyring(" Team ".to_owned()).await)?;
        NookVaultManager::apply_keyring_state_locally(&app_key, &stale).await?;
        assert_eq!(keyring_label().await?, "Team");
        let log = NookDatabase::load_keyring_log(&keyring_id).await?;
        assert_eq!(
            KeyringControlState::project(&log)?.public_name,
            KeyringPublicName::Published(PublicKeyringLabel::parse("Team")?)
        );
        assert_eq!(log.storage_bytes()?.len(), 3);
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn ensuring_a_log_does_not_publish_the_local_directory_label() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        let app_key = manager.unlocked_app_key()?;
        let keyring_id = NookVaultManager::current_keyring_id(&app_key).await?;
        WasmFixture::js(manager.ensure_keyring_control_log().await)?;
        let log = NookDatabase::load_keyring_log(&keyring_id).await?;
        assert_eq!(log.storage_bytes()?.len(), 1);
        let events = log.ordered_applicable_events()?;
        let [(_, genesis)] = events.as_slice() else {
            anyhow::bail!("expected a single genesis");
        };
        let nook_core::KeyringProvenance::Recorded { origin, rp_id, .. } = genesis.provenance()
        else {
            anyhow::bail!("expected a website origin");
        };
        let window = web_sys::window().ok_or_else(|| anyhow::anyhow!("missing test window"))?;
        assert_eq!(
            origin.as_str(),
            window
                .location()
                .origin()
                .map_err(|_| anyhow::anyhow!("missing test origin"))?
        );
        assert_eq!(rp_id.signed(), &nook_core::CreationRpId::Unrecorded);
        assert_eq!(
            KeyringControlState::project(&log)?.public_name,
            KeyringPublicName::Unpublished
        );
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn explicit_naming_cannot_found_a_different_keyring_namespace() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        let wrong_id = KeyringId::generate()?;
        let refused = manager
            .create_keyring_log(KeyringLogCreation {
                keyring_id: &wrong_id,
                public_name: KeyringPublicName::Published(PublicKeyringLabel::parse("Team")?),
            })
            .await;
        assert!(refused.is_err());
        assert!(NookDatabase::load_keyring_log(&wrong_id).await?.is_empty());
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn an_admitted_join_cannot_move_a_newly_named_keyring() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(manager.protect_passkey_fixture().await)?;
        let app_key = manager.unlocked_app_key()?;
        let local = NookVaultManager::current_keyring_id(&app_key).await?;
        let invited = KeyringId::generate()?;
        let join = LocalKeyStoreDbRebindLocalKeyring {
            local_keyring_id: &local,
            replicated_keyring_id: &invited,
            label: nook_core::AdoptedKeyringLabel::Invited("Invited"),
        };
        assert!(NookDatabase::load_keyring_log(&local).await?.is_empty());

        WasmFixture::js(manager.name_fresh_keyring("Team".to_owned()).await)?;
        assert!(NookDatabase::rebind_local_keyring(join).await.is_err());
        NookDatabase::rebind_local_keyring(LocalKeyStoreDbRebindLocalKeyring {
            local_keyring_id: &local,
            replicated_keyring_id: &local,
            label: nook_core::AdoptedKeyringLabel::Invited("Invited"),
        })
        .await?;
        assert_eq!(NookVaultManager::current_keyring_id(&app_key).await?, local);
        assert_eq!(keyring_label().await?, "Team");
        assert!(NookDatabase::load_keyring_log(&invited).await?.is_empty());
        assert_eq!(
            KeyringControlState::project(&NookDatabase::load_keyring_log(&local).await?)?
                .public_name,
            KeyringPublicName::Published(PublicKeyringLabel::parse("Team")?)
        );
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
