//! Create the replicated identity control log, or bind a new installation to
//! the identity an enrollment code invites it into.

use crate::TypedOutput;
use nook_core::{
    IdentityControlLog, IdentityControlOperation, IdentityControlState, IdentityEvent,
    IdentityEventInsertStatus, IdentityEventSigning, IdentityGenesisRequest, IdentityId,
    IdentityInvitationBinding, IdentityJoinKey, IdentityMemberKind, IdentityPublicName,
    LocalIdentityLog, MultiDeviceError, PublicKeyringLabel,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

use crate::manager::NookVaultManager;
use crate::storage::identity_log::{IdentityLogCreationWrite, IdentityLogOrigin, IdentityLogWrite};
use crate::storage::identity_record::KeyringDbRebindLocalIdentity;
use crate::{NookDatabase, NookError};

/// Result of making sure the current identity has a control log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "state", rename_all = "camelCase")]
pub enum NookIdentityLogEnsureOutcome {
    Existing,
    Created,
}

struct IdentityLogCreation<'a> {
    identity_id: &'a IdentityId,
    public_name: IdentityPublicName,
}

impl NookVaultManager {
    /// Sign operations as this installation and persist the event locally.
    /// The event must apply: an unauthorized append is an error, never a
    /// silently quarantined local write.
    pub(in crate::manager) async fn append_identity_operations(
        &mut self,
        operations: Vec<IdentityControlOperation>,
    ) -> Result<IdentityControlState, NookError> {
        let app_key = self.unlocked_app_key()?;
        let identity_id = Self::current_identity_id(&app_key).await?;
        let log = NookDatabase::load_identity_log(&identity_id).await?;
        let signing = self.ensure_signing_identity().await?;
        let created_at = Self::identity_event_time()?;
        let event = log.build_append(
            operations,
            &IdentityEventSigning {
                signing_key: signing.signing_key(),
                created_at: &created_at,
            },
        )?;
        let event =
            match event.body.operations.iter().find(|operation| {
                matches!(operation, IdentityControlOperation::VaultRegistered { .. })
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
                            state: &IdentityControlState::project(&log)?,
                        })?
                    }
                    super::CreationSite::Unavailable => event,
                },
                None => event,
            };
        let event_id = event.id()?;
        let bytes = event.serialize_storage_yaml()?;
        let inserted = log.insert(event).map_err(|rejection| rejection.cause)?;
        if inserted.status != IdentityEventInsertStatus::Applied {
            return Err(NookError::Precondition(
                nook_core::EnginePrecondition::IdentityEventNotApplied,
            ));
        }
        NookDatabase::save_identity_events(IdentityLogWrite {
            identity_id: &identity_id,
            events: &[(event_id, bytes)],
        })
        .await?;
        let state = IdentityControlState::project(&inserted.log)?;
        Self::apply_identity_state_locally(&app_key, &state).await?;
        Ok(state)
    }

    /// Whether the app key's local identity already has a control log.
    pub(in crate::manager) async fn local_identity_log(
        app_key: &nook_core::AppKey,
    ) -> Result<LocalIdentityLog, NookError> {
        let local = Self::current_identity_id(app_key).await?;
        Ok(
            if NookDatabase::load_identity_log(&local).await?.is_empty() {
                LocalIdentityLog::Empty
            } else {
                LocalIdentityLog::Replicated
            },
        )
    }

    /// Sign the founder genesis for an identity that has no log yet. Vaults
    /// join the log as they are opened here; other apps join by request.
    async fn create_identity_log(
        &mut self,
        request: IdentityLogCreation<'_>,
    ) -> Result<(), NookError> {
        let IdentityLogCreation {
            identity_id,
            public_name,
        } = request;
        let app_key = self.unlocked_app_key()?;
        let founder = self.own_identity_member_keys(&app_key).await?;
        let signing = self.ensure_signing_identity().await?;
        let created_at = Self::identity_event_time()?;
        let sign = || IdentityEventSigning {
            signing_key: signing.signing_key(),
            created_at: &created_at,
        };
        let genesis = IdentityEvent::genesis(IdentityGenesisRequest {
            identity_id,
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
        let mut log = IdentityControlLog::new(identity_id.clone())
            .insert(genesis)
            .map_err(|rejection| rejection.cause)?
            .log;
        if let IdentityPublicName::Published(name) = &public_name {
            let event = log.build_append(
                vec![IdentityControlOperation::IdentityPublicNameSet { name: name.clone() }],
                &sign(),
            )?;
            let inserted = log.insert(event).map_err(|rejection| rejection.cause)?;
            if inserted.status != IdentityEventInsertStatus::Applied {
                return Err(NookError::Precondition(
                    nook_core::EnginePrecondition::IdentityEventNotApplied,
                ));
            }
            log = inserted.log;
        }
        let state = IdentityControlState::project(&log)?;
        let origin = match &public_name {
            IdentityPublicName::Unpublished => IdentityLogOrigin::Unnamed,
            IdentityPublicName::Published(label) => IdentityLogOrigin::ExplicitName {
                app_key: &app_key,
                label,
            },
        };
        NookDatabase::create_identity_events(IdentityLogCreationWrite {
            origin,
            write: IdentityLogWrite {
                identity_id,
                events: &log.storage_bytes()?,
            },
        })
        .await?;
        Self::apply_identity_state_locally(&app_key, &state).await
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Create the identity's control log when this identity has none yet.
    #[wasm_bindgen]
    pub async fn ensure_identity_control_log(
        &mut self,
    ) -> Result<tsify::Ts<NookIdentityLogEnsureOutcome>, crate::NookRejection> {
        let app_key = self.unlocked_app_key()?;
        let identity_id = Self::current_identity_id(&app_key).await?;
        let outcome = if NookDatabase::load_identity_log(&identity_id)
            .await?
            .is_empty()
        {
            self.create_identity_log(IdentityLogCreation {
                identity_id: &identity_id,
                public_name: IdentityPublicName::Unpublished,
            })
            .await?;
            NookIdentityLogEnsureOutcome::Created
        } else {
            NookIdentityLogEnsureOutcome::Existing
        };
        Ok(outcome.encode()?)
    }

    /// Bind a freshly protected local identity to the identity an enrollment
    /// code invites it into, under the name the code carried. A local identity
    /// that already belongs to an identity refuses: another identity joins
    /// with its own app key.
    #[wasm_bindgen]
    pub async fn bind_local_identity_to_invitation(
        &mut self,
        identity_id: String,
        identity_label: String,
    ) -> Result<(), crate::NookRejection> {
        let invited = IdentityId::parse(&identity_id)?;
        let app_key = self.unlocked_app_key()?;
        let local_log = Self::local_identity_log(&app_key).await?;
        let binding = IdentityJoinKey {
            directory: &NookDatabase::load_identity_directory().await?,
            app_key: &app_key,
            invited: &invited,
            local_log,
        }
        .invite_binding()?;
        let IdentityInvitationBinding::Adopt { local_identity_id } = binding else {
            return Ok(());
        };
        NookDatabase::rebind_local_identity(KeyringDbRebindLocalIdentity {
            local_identity_id: &local_identity_id,
            replicated_identity_id: &invited,
            label: nook_core::AdoptedIdentityLabel::Invited(&identity_label),
        })
        .await?;
        Ok(())
    }

    /// Explicitly found and name this browser's fresh keyring. Retrying the
    /// same committed name is a no-op for the log.
    #[wasm_bindgen]
    pub async fn name_fresh_identity(&mut self, label: String) -> Result<(), crate::NookRejection> {
        let label = PublicKeyringLabel::parse(&label).map_err(NookError::from)?;
        let app_key = self.unlocked_app_key()?;
        let identity_id = Self::current_identity_id(&app_key).await?;
        let log = NookDatabase::load_identity_log(&identity_id).await?;
        if log.is_empty() {
            self.create_identity_log(IdentityLogCreation {
                identity_id: &identity_id,
                public_name: IdentityPublicName::Published(label),
            })
            .await?;
        } else {
            let state = IdentityControlState::project(&log)?;
            match (&state.public_name, state.member(app_key.app_id())) {
                (IdentityPublicName::Published(name), Some(member))
                    if name == &label && matches!(member.kind, IdentityMemberKind::App { .. }) =>
                {
                    Self::apply_identity_state_locally(&app_key, &state).await?;
                }
                _ => {
                    return Err(NookDatabase::map_domain_error(
                        MultiDeviceError::IdentityAlreadyInUse {
                            identity_id: identity_id.to_string(),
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
    pub async fn rename_identity(&mut self, label: String) -> Result<(), crate::NookRejection> {
        let name = PublicKeyringLabel::parse(&label).map_err(NookError::from)?;
        self.append_identity_operations(vec![IdentityControlOperation::IdentityPublicNameSet {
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

    async fn assert_setup_state(expected: crate::NookIdentitySetupState) -> anyhow::Result<()> {
        let locked = WasmFixture::js(crate::load_identity_directory_snapshot().await)?;
        assert_eq!(locked.length(), 1);
        assert_eq!(WasmFixture::js(locked.identity(0))?.setup_state(), expected);
        let selected = WasmFixture::js(crate::load_identity_snapshot().await)?;
        assert_eq!(
            WasmFixture::js(selected.snapshot())?.setup_state(),
            expected
        );
        Ok(())
    }

    async fn identity_label() -> anyhow::Result<String> {
        Ok(NookDatabase::load_identity_directory()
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
    async fn a_fresh_identity_takes_its_name_until_its_log_exists() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(
            manager
                .finish_pin_device_protection("naming pin".to_owned())
                .await,
        )?;
        assert_setup_state(crate::NookIdentitySetupState::Provisional).await?;
        // A blank name is refused and changes nothing.
        let before = identity_label().await?;
        assert!(manager.name_fresh_identity("   ".to_owned()).await.is_err());
        assert_eq!(identity_label().await?, before);

        // The key's own identity exists here, so it carries the name now.
        WasmFixture::js(manager.name_fresh_identity(" Solo ".to_owned()).await)?;
        assert_setup_state(crate::NookIdentitySetupState::Established).await?;
        assert_eq!(identity_label().await?, "Solo");
        let app_key = manager.unlocked_app_key()?;
        let identity_id = NookVaultManager::current_identity_id(&app_key).await?;
        let named = NookDatabase::load_identity_log(&identity_id).await?;
        assert_eq!(
            IdentityControlState::project(&named)?.public_name,
            IdentityPublicName::Published(PublicKeyringLabel::parse("Solo")?)
        );
        let original = named.storage_bytes()?;
        assert_eq!(original.len(), 2);
        WasmFixture::js(manager.name_fresh_identity("Solo".to_owned()).await)?;
        assert_eq!(
            NookDatabase::load_identity_log(&identity_id)
                .await?
                .storage_bytes()?,
            original
        );

        // Once its control log exists, the identity keeps its name.
        WasmFixture::js(manager.ensure_identity_control_log().await)?;
        assert!(
            manager
                .name_fresh_identity("Other".to_owned())
                .await
                .is_err()
        );
        assert_eq!(identity_label().await?, "Solo");
        let stale = IdentityControlState::project(&named)?;
        WasmFixture::js(manager.rename_identity(" Team ".to_owned()).await)?;
        NookVaultManager::apply_identity_state_locally(&app_key, &stale).await?;
        assert_eq!(identity_label().await?, "Team");
        let log = NookDatabase::load_identity_log(&identity_id).await?;
        assert_eq!(
            IdentityControlState::project(&log)?.public_name,
            IdentityPublicName::Published(PublicKeyringLabel::parse("Team")?)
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
        WasmFixture::js(
            manager
                .finish_pin_device_protection("naming pin".to_owned())
                .await,
        )?;
        let app_key = manager.unlocked_app_key()?;
        let identity_id = NookVaultManager::current_identity_id(&app_key).await?;
        WasmFixture::js(manager.ensure_identity_control_log().await)?;
        let log = NookDatabase::load_identity_log(&identity_id).await?;
        assert_eq!(log.storage_bytes()?.len(), 1);
        let events = log.ordered_applicable_events()?;
        let [(_, genesis)] = events.as_slice() else {
            anyhow::bail!("expected a single genesis");
        };
        let nook_core::IdentityProvenance::Recorded { origin, rp_id, .. } = genesis.provenance()?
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
        assert_eq!(
            rp_id.as_family().signed(),
            &nook_core::CreationRpId::Unrecorded
        );
        assert_eq!(
            IdentityControlState::project(&log)?.public_name,
            IdentityPublicName::Unpublished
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
    async fn explicit_naming_cannot_found_a_different_identity_namespace() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(
            manager
                .finish_pin_device_protection("naming pin".to_owned())
                .await,
        )?;
        let wrong_id = IdentityId::generate()?;
        let refused = manager
            .create_identity_log(IdentityLogCreation {
                identity_id: &wrong_id,
                public_name: IdentityPublicName::Published(PublicKeyringLabel::parse("Team")?),
            })
            .await;
        assert!(refused.is_err());
        assert!(NookDatabase::load_identity_log(&wrong_id).await?.is_empty());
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
    async fn an_admitted_join_cannot_move_a_newly_named_identity() -> anyhow::Result<()> {
        let mut manager = NookVaultManager::new();
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        WasmFixture::js(
            manager
                .finish_pin_device_protection("naming pin".to_owned())
                .await,
        )?;
        let app_key = manager.unlocked_app_key()?;
        let local = NookVaultManager::current_identity_id(&app_key).await?;
        let invited = IdentityId::generate()?;
        let join = KeyringDbRebindLocalIdentity {
            local_identity_id: &local,
            replicated_identity_id: &invited,
            label: nook_core::AdoptedIdentityLabel::Invited("Invited"),
        };
        assert!(NookDatabase::load_identity_log(&local).await?.is_empty());

        WasmFixture::js(manager.name_fresh_identity("Team".to_owned()).await)?;
        assert!(NookDatabase::rebind_local_identity(join).await.is_err());
        NookDatabase::rebind_local_identity(KeyringDbRebindLocalIdentity {
            local_identity_id: &local,
            replicated_identity_id: &local,
            label: nook_core::AdoptedIdentityLabel::Invited("Invited"),
        })
        .await?;
        assert_eq!(
            NookVaultManager::current_identity_id(&app_key).await?,
            local
        );
        assert_eq!(identity_label().await?, "Team");
        assert!(NookDatabase::load_identity_log(&invited).await?.is_empty());
        assert_eq!(
            IdentityControlState::project(&NookDatabase::load_identity_log(&local).await?)?
                .public_name,
            IdentityPublicName::Published(PublicKeyringLabel::parse("Team")?)
        );
        WasmFixture::js(manager.delete_local_browser_data().await)?;
        Ok(())
    }
}
