//! Consented website-login create/update for the unlocked extension session.
use crate::TypedInput;

use super::NookVaultManager;
use crate::NookError;
use crate::types::NookWebsiteLoginSavePlan;
use nook_core::{LoginHostMatch, LoginSecret, SecretId, SecretType, SecretValue};
use std::mem;
use wasm_bindgen::prelude::wasm_bindgen;
mod commit;

struct LoginSavePlanRequest<'a> {
    origin: &'a str,
    username: &'a str,
    password: &'a str,
}

struct LoginSaveCommitRequest<'a> {
    origin: &'a str,
    username: &'a str,
    password: &'a str,
    target: LoginSaveTarget,
}

enum LoginSaveTarget {
    Create,
    Replace(SecretId),
}

struct SavedLoginCandidate {
    secret_id: SecretId,
    login: LoginSecret,
}

impl TryFrom<&str> for LoginSaveTarget {
    type Error = NookError;

    fn try_from(raw: &str) -> Result<Self, NookError> {
        if raw.is_empty() {
            return Ok(Self::Create);
        }
        Ok(Self::Replace(SecretId::parse(raw)?))
    }
}

impl NookVaultManager {
    fn ensure_login_save_extension_capability(&self) -> Result<(), NookError> {
        self.ensure_passkey_extension_capability()
    }

    fn plan_matching_login_save(
        &self,
        request: &LoginSavePlanRequest<'_>,
    ) -> Result<NookWebsiteLoginSavePlan, NookError> {
        self.login_save_decision(request)
            .map(NookWebsiteLoginSavePlan::from_decision)
    }

    fn login_save_decision(
        &self,
        request: &LoginSavePlanRequest<'_>,
    ) -> Result<nook_core::WebsiteLoginSaveDecision, NookError> {
        let crypto = self.vault.crypto.get()?;
        let mut owned_logins: Vec<SavedLoginCandidate> = Vec::new();
        for (id, (secret_type, _)) in &self.vault.meta.secrets {
            let SecretType::Login = secret_type else {
                continue;
            };
            let mut record =
                nook_core::VaultSecretSession::new(&self.vault.meta.secrets, crypto).decrypt(id)?;
            let SecretValue::Login(login) = &mut record.data else {
                record.zeroize_plaintext();
                continue;
            };
            let LoginHostMatch::Matched = (nook_core::LoginHostMatchRequest {
                website_url: &login.website_url,
                origin: request.origin,
            })
            .assess() else {
                record.zeroize_plaintext();
                continue;
            };
            owned_logins.push(SavedLoginCandidate {
                secret_id: id.clone(),
                login: LoginSecret {
                    website_url: mem::take(&mut login.website_url),
                    username: mem::take(&mut login.username),
                    password: mem::take(&mut login.password),
                    notes: String::new(),
                },
            });
            record.zeroize_plaintext();
        }
        let candidates: Vec<nook_core::WebsiteLoginSaveCandidate<'_>> = owned_logins
            .iter()
            .map(|candidate| nook_core::WebsiteLoginSaveCandidate {
                secret_id: &candidate.secret_id,
                login: &candidate.login,
            })
            .collect();
        let decision = nook_core::WebsiteLoginSaveRequest {
            origin: request.origin,
            username: request.username,
            password: request.password,
            candidates: &candidates,
        }
        .decide();
        Ok(decision)
    }
}

#[cfg(test)]
mod tests {
    use super::{LoginSavePlanRequest, NookVaultManager};
    use crate::manager::VaultCryptoState;
    use crate::types::NookWebsiteLoginSaveDecision;
    use nook_core::{
        LoginSecret, SecretId, SecretType, SecretValue, StoredRecordPayload, VaultCrypto, VaultKeys,
    };

    struct LoginSaveSiteCase {
        saved: &'static str,
        origin: &'static str,
        expected: NookWebsiteLoginSaveDecision,
    }

    #[cfg_attr(target_arch = "wasm32", wasm_bindgen_test::wasm_bindgen_test)]
    #[cfg_attr(not(target_arch = "wasm32"), test)]
    fn save_planner_uses_general_registrable_domain_admission() -> anyhow::Result<()> {
        for case in [
            LoginSaveSiteCase {
                saved: "https://one.widget-tools.com/login",
                origin: "https://two.widget-tools.com",
                expected: NookWebsiteLoginSaveDecision::AlreadySaved,
            },
            LoginSaveSiteCase {
                saved: "https://one.sample.co.uk/login",
                origin: "https://sample.co.uk",
                expected: NookWebsiteLoginSaveDecision::AlreadySaved,
            },
            LoginSaveSiteCase {
                saved: "https://www.github.io/login",
                origin: "https://github.io",
                expected: NookWebsiteLoginSaveDecision::Create,
            },
            LoginSaveSiteCase {
                saved: "https://www.github.io/login",
                origin: "https://login.www.github.io",
                expected: NookWebsiteLoginSaveDecision::AlreadySaved,
            },
            LoginSaveSiteCase {
                saved: "https://a.foo.ck/login",
                origin: "https://b.foo.ck",
                expected: NookWebsiteLoginSaveDecision::Create,
            },
            LoginSaveSiteCase {
                saved: "https://a.www.ck/login",
                origin: "https://b.www.ck",
                expected: NookWebsiteLoginSaveDecision::AlreadySaved,
            },
            LoginSaveSiteCase {
                saved: "https://one.sample.nookunknown/login",
                origin: "https://two.sample.nookunknown",
                expected: NookWebsiteLoginSaveDecision::AlreadySaved,
            },
            LoginSaveSiteCase {
                saved: "https://microsoft.com/login",
                origin: "https://login.microsoftonline.com",
                expected: NookWebsiteLoginSaveDecision::Create,
            },
        ] {
            let keys = VaultKeys::generate()?;
            let crypto = VaultCrypto::new(&keys.secrets_key)?;
            let mut manager = NookVaultManager::new();
            let login = SecretValue::Login(LoginSecret {
                website_url: case.saved.to_owned(),
                username: "synthetic-account".to_owned(),
                password: "synthetic-password".to_owned(),
                notes: String::new(),
            });
            let ciphertext = crypto.encrypt_value(login.to_yaml()?.as_str())?;
            manager.vault.meta.secrets.insert(
                SecretId::parse("secret_SMypl8K0w9a")?,
                (
                    SecretType::Login,
                    StoredRecordPayload::from_age_armored(ciphertext),
                ),
            );
            manager.vault.crypto = VaultCryptoState::unlock(keys)?;
            let plan = manager.plan_matching_login_save(&LoginSavePlanRequest {
                origin: case.origin,
                username: "synthetic-account",
                password: "synthetic-password",
            })?;
            assert_eq!(plan.decision(), case.expected);
        }
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::manager::VaultCryptoState;
    use crate::types::NookWebsiteLoginSaveDecision;
    use nook_auth2::AppKey;
    use nook_companion_core::{
        AuthenticationOutcomeObservation, AuthenticationWorkflowKind, LoginAuthFieldPresence,
        LoginManualCheckpoint, LoginSaveOutcomeObservation, LoginSubmissionOrigin,
        LoginSubmissionPageUrl, LoginSubmissionPresence, LoginSubmissionTransition,
        SessionSecretText, SubmittedLoginSaveTarget,
    };

    #[derive(serde::Serialize)]
    struct SubmittedLoginFixture {
        origin: LoginSubmissionPageUrl,
        username: SessionSecretText,
        password: SessionSecretText,
        target: SubmittedLoginSaveTarget,
        evidence: LoginSaveOutcomeObservation,
    }

    impl TryFrom<SubmittedLoginFixture>
        for tsify::Ts<nook_companion_core::SubmittedWebsiteLoginSaveRequest>
    {
        type Error = serde_wasm_bindgen::Error;

        fn try_from(fixture: SubmittedLoginFixture) -> Result<Self, Self::Error> {
            Ok(Self::new_unchecked(serde_wasm_bindgen::to_value(&fixture)?))
        }
    }

    use nook_core::{
        LoginSecret, SecretId, SecretType, SecretValue, StoredRecordPayload, VaultCrypto,
    };
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    fn insert_login(
        manager: &mut NookVaultManager,
        crypto: &VaultCrypto,
        id: &str,
        username: &str,
        password: &str,
    ) -> anyhow::Result<()> {
        let value = SecretValue::Login(LoginSecret {
            website_url: "https://example.com/login".to_owned(),
            username: username.to_owned(),
            password: password.to_owned(),
            notes: String::new(),
        });
        let ciphertext = crypto.encrypt_value(value.to_yaml()?.as_str())?;
        manager.vault.meta.secrets.insert(
            SecretId::parse(id)?,
            (
                SecretType::Login,
                StoredRecordPayload::from_age_armored(ciphertext),
            ),
        );
        Ok(())
    }

    fn manager_with_login(username: &str, password: &str) -> anyhow::Result<NookVaultManager> {
        let keys = nook_core::VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let mut manager = NookVaultManager::new();
        insert_login(
            &mut manager,
            &crypto,
            "secret_existing_01",
            username,
            password,
        )?;
        manager.vault.crypto = VaultCryptoState::unlock(keys)?;
        Ok(manager)
    }

    #[wasm_bindgen_test]
    fn save_plans_cover_create_update_already_saved_and_invalid() -> anyhow::Result<()> {
        let mut empty = NookVaultManager::new();
        let keys = nook_core::VaultKeys::generate()?;
        empty.vault.crypto = VaultCryptoState::unlock(keys)?;
        assert_eq!(
            empty
                .plan_matching_login_save(&LoginSavePlanRequest {
                    origin: "https://example.com",
                    username: "alice",
                    password: "new",
                })?
                .decision(),
            NookWebsiteLoginSaveDecision::Create
        );
        assert_eq!(
            empty
                .plan_matching_login_save(&LoginSavePlanRequest {
                    origin: "",
                    username: "alice",
                    password: "new",
                })?
                .decision(),
            NookWebsiteLoginSaveDecision::Invalid
        );
        assert_eq!(
            empty
                .plan_matching_login_save(&LoginSavePlanRequest {
                    origin: "https://example.com",
                    username: "",
                    password: "new",
                })?
                .decision(),
            NookWebsiteLoginSaveDecision::Invalid
        );

        let existing = manager_with_login("alice", "old")?;
        let update = existing.plan_matching_login_save(&LoginSavePlanRequest {
            origin: "https://example.com",
            username: "alice",
            password: "new",
        })?;
        assert_eq!(update.decision(), NookWebsiteLoginSaveDecision::Update);
        assert_eq!(
            update.secret_id().ok().as_deref(),
            Some("secret_existing_01")
        );
        let already = existing.plan_matching_login_save(&LoginSavePlanRequest {
            origin: "https://example.com",
            username: "alice",
            password: "old",
        })?;
        assert_eq!(
            already.decision(),
            NookWebsiteLoginSaveDecision::AlreadySaved
        );
        assert_eq!(
            already.secret_id().ok().as_deref(),
            Some("secret_existing_01")
        );
        assert_eq!(
            existing
                .plan_matching_login_save(&LoginSavePlanRequest {
                    origin: "https://other.example",
                    username: "alice",
                    password: "new",
                })?
                .decision(),
            NookWebsiteLoginSaveDecision::Create
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn save_commit_rejects_invalid_targets_before_storage() -> anyhow::Result<()> {
        assert!(LoginSaveTarget::try_from("github.com").is_err());
        let mut manager = manager_with_login("alice", "old")?;
        assert!(
            manager
                .commit_matching_login_save(LoginSaveCommitRequest {
                    origin: "https://example.com",
                    username: "",
                    password: "new",
                    target: LoginSaveTarget::Create,
                })
                .await
                .is_err()
        );
        assert!(
            manager
                .commit_matching_login_save(LoginSaveCommitRequest {
                    origin: "https://example.com",
                    username: "alice",
                    password: "new",
                    target: LoginSaveTarget::Replace(SecretId::parse("secret_wrong_00001")?),
                })
                .await
                .is_err()
        );

        let keys = nook_core::VaultKeys::generate()?;
        let mut empty = NookVaultManager::new();
        empty.vault.crypto = VaultCryptoState::unlock(keys)?;
        assert!(
            empty
                .commit_matching_login_save(LoginSaveCommitRequest {
                    origin: "https://example.com",
                    username: "alice",
                    password: "new",
                    target: LoginSaveTarget::Replace(SecretId::parse("secret_unexpected1")?),
                })
                .await
                .is_err()
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn exact_spaced_password_skips_a_duplicate_write() -> anyhow::Result<()> {
        let mut manager = manager_with_login("alice", " password ")?;
        manager
            .commit_matching_login_save(LoginSaveCommitRequest {
                origin: "https://example.com",
                username: "alice",
                password: " password ",
                target: LoginSaveTarget::Create,
            })
            .await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn generic_iframe_marker_is_rejected_at_typed_commit_boundary() -> anyhow::Result<()> {
        let mut manager = manager_with_login("alice", "current")?;
        manager.device.identity_private_key =
            AppKey::generate()?.secret_string().into_inner().into();
        let request = SubmittedLoginFixture {
            origin: LoginSubmissionPageUrl::try_from("https://example.com".to_owned())?,
            username: serde_json::from_str("\"alice\"")?,
            password: serde_json::from_str("\"current\"")?,
            target: SubmittedLoginSaveTarget::Create,
            evidence: LoginSaveOutcomeObservation {
                observation: AuthenticationOutcomeObservation {
                    success_marker_present: true,
                    in_iframe: true,
                    elapsed_ms: 1_000.into(),
                    ..Default::default()
                },
                captured_workflow: AuthenticationWorkflowKind::Login,
                submission: LoginSubmissionPresence::Captured,
                origin: LoginSubmissionOrigin::SameOrigin,
                initial_auth_fields: LoginAuthFieldPresence::Present,
                transition: LoginSubmissionTransition::DocumentNavigation,
                checkpoint: LoginManualCheckpoint::Clear,
                no_auth_elapsed_ms: 750.into(),
                baseline_controls: Vec::new(),
                current_controls: Vec::new(),
            },
        };
        assert!(manager.ensure_login_save_extension_capability().is_ok());
        assert!(manager.vault.crypto.get().is_ok());
        let result = manager
            .commit_submitted_website_login_save(&tsify::Ts::try_from(request)?)
            .await;
        assert!(
            result.is_err(),
            "generic iframe cannot save despite explicit marker"
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn marker_without_route_or_new_control_is_rejected_at_typed_commit_boundary()
    -> anyhow::Result<()> {
        let mut manager = manager_with_login("alice", "current")?;
        manager.device.identity_private_key =
            AppKey::generate()?.secret_string().into_inner().into();
        assert!(manager.ensure_login_save_extension_capability().is_ok());
        assert!(manager.vault.crypto.get().is_ok());
        for transition in [
            LoginSubmissionTransition::None,
            LoginSubmissionTransition::SameDocumentMutation,
            LoginSubmissionTransition::DocumentNavigation,
        ] {
            let request = SubmittedLoginFixture {
                origin: LoginSubmissionPageUrl::try_from("https://example.com".to_owned())?,
                username: serde_json::from_str("\"alice\"")?,
                password: serde_json::from_str("\"current\"")?,
                target: SubmittedLoginSaveTarget::Create,
                evidence: LoginSaveOutcomeObservation {
                    observation: AuthenticationOutcomeObservation {
                        success_marker_present: true,
                        elapsed_ms: 1_000.into(),
                        ..Default::default()
                    },
                    captured_workflow: AuthenticationWorkflowKind::Login,
                    submission: LoginSubmissionPresence::Captured,
                    origin: LoginSubmissionOrigin::SameOrigin,
                    initial_auth_fields: LoginAuthFieldPresence::Present,
                    transition,
                    checkpoint: LoginManualCheckpoint::Clear,
                    no_auth_elapsed_ms: 750.into(),
                    baseline_controls: Vec::new(),
                    current_controls: Vec::new(),
                },
            };
            let outcome = manager
                .commit_submitted_website_login_save(&tsify::Ts::try_from(request)?)
                .await;
            // The exact saved credential is a no-op only after eligible navigation.
            assert_eq!(
                outcome.is_ok(),
                transition == LoginSubmissionTransition::DocumentNavigation
            );
        }
        Ok(())
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    #[wasm_bindgen]
    pub async fn plan_website_login_save(
        &mut self,
        origin: &str,
        username: &str,
        password: &str,
    ) -> Result<NookWebsiteLoginSavePlan, crate::NookRejection> {
        self.ensure_login_save_extension_capability()?;
        self.ensure_vault_crypto_from_cache().await?;
        self.plan_matching_login_save(&LoginSavePlanRequest {
            origin,
            username,
            password,
        })
        .map_err(Into::into)
    }

    #[wasm_bindgen]
    pub async fn commit_website_login_save(
        &mut self,
        origin: &str,
        username: &str,
        password: &str,
        replace_secret_id: &str,
    ) -> Result<(), crate::NookRejection> {
        self.ensure_login_save_extension_capability()?;
        self.ensure_vault_crypto_from_cache().await?;
        let target = LoginSaveTarget::try_from(replace_secret_id)?;
        self.commit_matching_login_save(LoginSaveCommitRequest {
            origin,
            username,
            password,
            target,
        })
        .await
        .map_err(Into::into)
    }

    /// A generic submitted-login save additionally revalidates its current
    /// eligibility in Rust before entering the existing authorized write path.
    #[wasm_bindgen]
    pub async fn commit_submitted_website_login_save(
        &mut self,
        request: &tsify::Ts<nook_companion_core::SubmittedWebsiteLoginSaveRequest>,
    ) -> Result<(), crate::NookRejection> {
        self.ensure_login_save_extension_capability()?;
        self.ensure_vault_crypto_from_cache().await?;
        self.commit_submitted_login(request.decode()?)
            .await
            .map_err(Into::into)
    }
}
