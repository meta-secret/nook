//! Sign a replacement choice only for the verified alternatives shown by the dialog.

use super::NookVaultManager;
use crate::NookError;
use crate::manager::ManagerError;
use nook_auth2::UserSecretId;
use nook_core::VaultOperation;
use wasm_bindgen::prelude::wasm_bindgen;

struct CurrentConflict<'a> {
    manager: &'a mut NookVaultManager,
    observed: crate::NookReplacementConflict,
}

struct SelectedReplacement<'a> {
    manager: &'a mut NookVaultManager,
    parents: Vec<nook_core::EventId>,
    old_id: UserSecretId,
    chosen_secret_id: UserSecretId,
    rejected_secret_ids: Vec<UserSecretId>,
}

impl NookVaultManager {
    async fn check_displayed_conflict(
        &mut self,
        observed: crate::NookReplacementConflict,
    ) -> Result<CurrentConflict<'_>, crate::NookRejection> {
        self.vault.crypto.get()?;
        observed
            .verify_parents(&self.event_log.heads)
            .map_err(ManagerError::ConflictParents)?;
        if !self.list_projection_conflicts().await?.contains(&observed) {
            return Err(NookError::Database(
                "Vault changed before the event could commit.".to_owned(),
            )
            .into());
        }
        Ok(CurrentConflict {
            manager: self,
            observed,
        })
    }
}

impl<'a> CurrentConflict<'a> {
    fn select(self, chosen_secret_id: UserSecretId) -> Result<SelectedReplacement<'a>, NookError> {
        let displayed = self.observed.displayed_choices();
        // Stored SecretId can also name a metadata row. Resolution is restricted
        // to strict user-secret IDs even on historical signed graphs.
        let old_id = UserSecretId::try_from(displayed.old_secret_id.clone())?;
        if !displayed
            .candidates
            .iter()
            .any(|(_, candidate)| chosen_secret_id == *candidate)
        {
            return Err(NookError::Database(
                "Chosen secret is not part of this replacement conflict.".to_owned(),
            ));
        }
        let rejected_secret_ids = displayed
            .candidates
            .iter()
            .filter(|(_, candidate)| chosen_secret_id != *candidate)
            .map(|(_, id)| UserSecretId::try_from(id.clone()))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(SelectedReplacement {
            parents: self.manager.event_log.heads.clone(),
            manager: self.manager,
            old_id,
            chosen_secret_id,
            rejected_secret_ids,
        })
    }
}

impl SelectedReplacement<'_> {
    async fn append(self) -> Result<(), NookError> {
        let resolution = VaultOperation::SecretConflictResolved {
            old_id: self.old_id.into(),
            chosen_secret_id: self.chosen_secret_id.into(),
            rejected_secret_ids: self
                .rejected_secret_ids
                .into_iter()
                .map(Into::into)
                .collect(),
        };
        self.manager.activate_event_log_mode().await?;
        self.manager
            .append_observed_operations(vec![resolution], self.parents)
            .await?;
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen]
    pub async fn resolve_projection_conflict(
        &mut self,
        observed: crate::NookReplacementConflict,
        chosen_secret_id: String,
    ) -> Result<(), crate::NookRejection> {
        let chosen_id = UserSecretId::try_from(chosen_secret_id.as_str())?;
        self.check_displayed_conflict(observed)
            .await?
            .select(chosen_id)?
            .append()
            .await
            .map_err(Into::into)
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::NookVaultManager;
    use crate::storage::event_db::{RemoteEventUnion, VaultEventPersistence};
    use crate::test_fixtures::FixtureFailure;
    use crate::{NookDatabase, NookReplacementConflict};
    use anyhow::Context as _;
    use nook_core::{
        AppKey, EventLookup, LoginSecret, ReplacementProjection, SecretAdditionInput, SecretId,
        SecretPayloadYaml, SecretReplacementContent, SecretReplacementInput, SecretType,
        SecretValue, StoreId, VaultOperation,
    };
    use wasm_bindgen_test::wasm_bindgen_test;

    struct Fork {
        manager: NookVaultManager,
        original: SecretId,
        left: SecretId,
        right: SecretId,
    }

    impl Fork {
        fn login(value: &str) -> SecretValue {
            SecretValue::Login(LoginSecret {
                website_url: "https://fixture.invalid".to_owned(),
                username: "fixture".to_owned(),
                password: value.to_owned(),
                notes: String::new(),
            })
        }

        async fn new() -> anyhow::Result<Self> {
            let mut manager = NookVaultManager::new();
            manager
                .delete_local_browser_data()
                .await
                .map_err(FixtureFailure::from)
                .context("clear fixture")?;
            let identity = AppKey::generate();
            manager.protect_test_identity(&identity).await?;
            manager.initialize_genesis_vault(&identity)?;
            manager.vault.store_id = StoreId::generate()?.to_string();
            manager.bootstrap_event_log_genesis().await?;
            let original = SecretId::generate()?;
            let left = SecretId::generate()?;
            let right = SecretId::generate()?;
            manager
                .add_secret_inner(SecretAdditionInput {
                    id: original.clone().into(),
                    secret_type: SecretType::Login,
                    data: SecretPayloadYaml::try_from(&Self::login("original"))?,
                })
                .await
                .context("create fixture")?;
            let operation = SecretReplacementInput {
                new_id: right.clone().into(),
                content: SecretReplacementContent::Ordinary {
                    old_id: original.clone().into(),
                    secret_type: SecretType::Login,
                    data: SecretPayloadYaml::try_from(&Self::login("offline"))?,
                },
            }
            .fingerprint(&manager.vault.crypto.keys()?.secrets_key)?
            .stage(&ReplacementProjection {
                live: &manager.vault.meta,
                crypto: manager.vault.crypto.get()?,
            })?;
            let parents = manager.event_log.heads.clone();
            let epoch = manager.ensure_key_epoch().await?;
            let remote = manager
                .build_vault_operations_event(vec![operation], parents, epoch)
                .await?;
            manager
                .replace_secret_with_projection_verification(SecretReplacementInput {
                    new_id: left.clone().into(),
                    content: SecretReplacementContent::Ordinary {
                        old_id: original.clone().into(),
                        secret_type: SecretType::Login,
                        data: SecretPayloadYaml::try_from(&Self::login("local"))?,
                    },
                })
                .await
                .context("local branch")?;
            let (heads, _) = VaultEventPersistence::from(manager.vault.store_id.as_str())
                .union_remote(RemoteEventUnion {
                    events: &[(remote.event.id()?, remote.bytes.into())],
                })
                .await?;
            manager.event_log.heads = heads;
            manager.apply_event_projection_to_session().await?;
            Ok(Self {
                manager,
                original,
                left,
                right,
            })
        }

        async fn conflict(&self) -> anyhow::Result<NookReplacementConflict> {
            let mut conflicts = self
                .manager
                .list_projection_conflicts()
                .await
                .map_err(FixtureFailure::from)
                .context("list choices")?;
            assert_eq!(conflicts.len(), 1);
            let conflict = conflicts
                .pop()
                .ok_or_else(|| anyhow::anyhow!("missing conflict"))?;
            assert_eq!(conflict.displayed_choices().old_secret_id, self.original);
            Ok(conflict)
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn causal_choice_binds_the_displayed_successors_and_all_signed_parents()
    -> anyhow::Result<()> {
        let mut fork = Fork::new().await?;
        let original = fork.conflict().await?;
        let successor = SecretId::generate()?;
        fork.manager
            .replace_secret_with_projection_verification(SecretReplacementInput {
                new_id: successor.clone().into(),
                content: SecretReplacementContent::Ordinary {
                    old_id: fork.left.clone().into(),
                    secret_type: SecretType::Login,
                    data: SecretPayloadYaml::try_from(&Fork::login("successor"))?,
                },
            })
            .await
            .context("successor edit")?;
        let after_edit = fork.manager.event_log.heads.clone();
        assert!(
            fork.manager
                .resolve_projection_conflict(original, fork.right.to_string())
                .await
                .is_err()
        );
        assert_eq!(fork.manager.event_log.heads, after_edit);
        let changed = fork.conflict().await?;
        assert!(
            changed
                .displayed_choices()
                .candidates
                .iter()
                .any(|(_, id)| id == &successor)
        );
        assert!(
            !changed
                .displayed_choices()
                .candidates
                .iter()
                .any(|(_, id)| id == &fork.left)
        );
        assert!(
            fork.manager
                .resolve_projection_conflict(changed.snapshot(), fork.left.to_string())
                .await
                .is_err()
        );
        fork.manager
            .delete_secret(fork.right.to_string())
            .await
            .map_err(FixtureFailure::from)
            .context("delete branch")?;
        assert!(
            fork.manager
                .resolve_projection_conflict(changed, successor.to_string())
                .await
                .is_err()
        );
        let survivor = fork.conflict().await?;
        assert_eq!(
            survivor
                .displayed_choices()
                .candidates
                .iter()
                .map(|(_, id)| id)
                .collect::<Vec<_>>(),
            vec![&successor]
        );
        let parents = fork.manager.event_log.heads.clone();
        survivor.verify_parents(&parents)?;
        fork.manager
            .resolve_projection_conflict(survivor, successor.to_string())
            .await
            .map_err(FixtureFailure::from)
            .context("confirm surviving branch")?;
        let store_id = &fork.manager.vault.store_id;
        let graph = NookDatabase::load_local_event_store(store_id)
            .await?
            .load_graph(store_id)?;
        let heads = graph.heads();
        let [head] = heads.as_slice() else {
            anyhow::bail!("single resolved head expected")
        };
        let EventLookup::Recorded(event) = graph.get(head) else {
            anyhow::bail!("missing resolution")
        };
        assert_eq!(event.body.parents, parents);
        assert!(
            matches!(event.body.operations.as_slice(), [VaultOperation::SecretConflictResolved {old_id,chosen_secret_id,rejected_secret_ids}] if *old_id == fork.original && *chosen_secret_id == successor && rejected_secret_ids.is_empty())
        );
        assert!(
            fork.manager
                .list_projection_conflicts()
                .await
                .map_err(FixtureFailure::from)
                .context("recheck projection")?
                .is_empty()
        );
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
    async fn causal_choice_rejects_a_new_frontier_even_with_the_same_choices() -> anyhow::Result<()>
    {
        let mut fork = Fork::new().await?;
        let displayed = fork.conflict().await?;
        let old_heads = fork.manager.event_log.heads.clone();
        displayed.verify_parents(&old_heads)?;
        let epoch = fork.manager.ensure_key_epoch().await?;
        let signed = fork
            .manager
            .build_vault_operations_event(
                vec![VaultOperation::SecretConflictResolved {
                    old_id: fork.original.clone(),
                    chosen_secret_id: fork.left.clone(),
                    rejected_secret_ids: vec![fork.right.clone()],
                }],
                old_heads.clone(),
                epoch,
            )
            .await?;
        fork.manager.append_vault_operations(Vec::new()).await?;
        assert!(
            fork.manager
                .persist_built_vault_event(signed)
                .await
                .is_err()
        );
        let current = fork.conflict().await?;
        assert_eq!(
            displayed.candidate_secret_ids(),
            current.candidate_secret_ids()
        );
        assert!(
            fork.manager
                .resolve_projection_conflict(displayed, fork.left.to_string())
                .await
                .is_err()
        );
        let durable = fork.manager.event_log.heads.clone();
        fork.manager.event_log.heads = old_heads;
        assert!(
            fork.manager
                .resolve_projection_conflict(current.snapshot(), fork.left.to_string())
                .await
                .is_err()
        );
        let before = fork.manager.vault.meta.secrets.clone();
        assert!(
            fork.manager
                .delete_secret(fork.left.to_string())
                .await
                .is_err()
        );
        assert!(
            fork.manager
                .replace_secret_with_projection_verification(SecretReplacementInput {
                    new_id: SecretId::generate()?.into(),
                    content: SecretReplacementContent::Ordinary {
                        old_id: fork.right.clone().into(),
                        secret_type: SecretType::Login,
                        data: SecretPayloadYaml::try_from(&Fork::login("stale"))?,
                    },
                })
                .await
                .is_err()
        );
        assert!(fork.manager.vault.meta.secrets == before);
        fork.manager.event_log.heads.clone_from(&durable);
        fork.manager.clear_vault_keys();
        assert!(
            fork.manager
                .resolve_projection_conflict(current, fork.left.to_string())
                .await
                .is_err()
        );
        assert_eq!(
            NookDatabase::load_heads(&fork.manager.vault.store_id).await?,
            durable
        );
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
    async fn causal_choice_uses_both_heads_and_rejects_only_the_other_live_tip()
    -> anyhow::Result<()> {
        let mut fork = Fork::new().await?;
        let displayed = fork.conflict().await?;
        let parents = fork.manager.event_log.heads.clone();
        displayed.verify_parents(&parents)?;
        assert_eq!(parents.len(), 2);
        fork.manager
            .resolve_projection_conflict(displayed, fork.left.to_string())
            .await
            .map_err(FixtureFailure::from)
            .context("select left")?;
        let store_id = &fork.manager.vault.store_id;
        let graph = NookDatabase::load_local_event_store(store_id)
            .await?
            .load_graph(store_id)?;
        let heads = graph.heads();
        let [head] = heads.as_slice() else {
            anyhow::bail!("expected single resolution")
        };
        let EventLookup::Recorded(event) = graph.get(head) else {
            anyhow::bail!("missing resolution")
        };
        assert_eq!(event.body.parents, parents);
        assert!(matches!(event.body.operations.as_slice(),
        [VaultOperation::SecretConflictResolved {old_id,chosen_secret_id,rejected_secret_ids}]
        if *old_id == fork.original && *chosen_secret_id == fork.left && rejected_secret_ids.as_slice() == [fork.right]));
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
    async fn causal_choice_reused_tombstone_id_cannot_poison_the_durable_log() -> anyhow::Result<()>
    {
        let mut fork = Fork::new().await?;
        let initial = fork.manager.event_log.heads.clone();
        let before = fork.manager.vault.meta.secrets.clone();
        assert!(
            fork.manager
                .add_secret_inner(SecretAdditionInput {
                    id: fork.original.clone().into(),
                    secret_type: SecretType::Login,
                    data: SecretPayloadYaml::try_from(&Fork::login("colliding version"))?,
                })
                .await
                .is_err()
        );
        assert!(
            fork.manager
                .replace_secret_with_projection_verification(SecretReplacementInput {
                    new_id: fork.original.clone().into(),
                    content: SecretReplacementContent::Ordinary {
                        old_id: fork.left.clone().into(),
                        secret_type: SecretType::Login,
                        data: SecretPayloadYaml::try_from(&Fork::login("colliding version"))?,
                    },
                })
                .await
                .is_err()
        );
        assert!(fork.manager.vault.meta.secrets == before);
        assert_eq!(
            NookDatabase::load_heads(&fork.manager.vault.store_id).await?,
            initial
        );
        assert_eq!(fork.conflict().await?.candidate_secret_ids().len(), 2);
        Ok(())
    }
}
