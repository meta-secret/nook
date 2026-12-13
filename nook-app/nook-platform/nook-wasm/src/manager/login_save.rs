//! Consented website-login create/update for the unlocked extension session.
use crate::TypedInput;

use super::NookVaultManager;
use crate::NookError;
use crate::types::{NookWebsiteLoginSaveDecision, NookWebsiteLoginSavePlan};
use nook_companion_core::{LoginSaveEligibility, SubmittedLoginSaveTarget};
use nook_core::{LoginHostMatch, LoginSecret, SecretFormFields, SecretId, SecretType, SecretValue};
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::{Zeroize, Zeroizing};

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

impl LoginSaveTarget {
    fn from_external(raw: &str) -> Self {
        if raw.is_empty() {
            return Self::Create;
        }
        let id = SecretId::parse(raw).unwrap_or_else(|_| SecretId::from_vault_record(raw));
        Self::Replace(id)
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
                    website_url: std::mem::take(&mut login.website_url),
                    username: std::mem::take(&mut login.username),
                    password: std::mem::take(&mut login.password),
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
        Ok(NookWebsiteLoginSavePlan::from_decision(decision))
    }

    async fn commit_matching_login_save(
        &mut self,
        request: LoginSaveCommitRequest<'_>,
    ) -> Result<(), NookError> {
        let mut username = Zeroizing::new(request.username.trim().to_owned());
        let mut password = Zeroizing::new(request.password.to_owned());
        if username.is_empty() || password.is_empty() {
            username.zeroize();
            password.zeroize();
            return Err(NookError::Database(
                "Login username and password are required.".to_owned(),
            ));
        }
        let plan = self.plan_matching_login_save(&LoginSavePlanRequest {
            origin: request.origin,
            username: &username,
            password: &password,
        })?;
        let decision = plan.decision();
        let planned_replace = plan.secret_id();
        match decision {
            NookWebsiteLoginSaveDecision::AlreadySaved => {
                username.zeroize();
                password.zeroize();
                return Ok(());
            }
            NookWebsiteLoginSaveDecision::Invalid => {
                username.zeroize();
                password.zeroize();
                return Err(NookError::Database(
                    "Captured login is not valid to save.".to_owned(),
                ));
            }
            NookWebsiteLoginSaveDecision::Update => {
                let expected = planned_replace.map_err(|_| {
                    NookError::Database("Login update is missing the existing secret.".to_owned())
                })?;
                let LoginSaveTarget::Replace(provided) = &request.target else {
                    username.zeroize();
                    password.zeroize();
                    return Err(NookError::Database(
                        "Login update target does not match the planned secret.".to_owned(),
                    ));
                };
                if provided.to_string() != expected {
                    username.zeroize();
                    password.zeroize();
                    return Err(NookError::Database(
                        "Login update target does not match the planned secret.".to_owned(),
                    ));
                }
            }
            NookWebsiteLoginSaveDecision::Create => {
                if !matches!(&request.target, LoginSaveTarget::Create) {
                    username.zeroize();
                    password.zeroize();
                    return Err(NookError::Database(
                        "Login create must not target an existing secret.".to_owned(),
                    ));
                }
            }
        }

        let yaml = SecretFormFields::build_secret_yaml_from_form(&SecretFormFields::Login(
            nook_core::LoginSecretForm {
                website_url: request.origin.to_owned(),
                username: username.as_str().to_owned(),
                password: password.as_str().to_owned(),
                notes: String::new(),
            },
        ))
        .map_err(|error| NookError::Database(error.to_string()))?;
        username.zeroize();
        password.zeroize();
        let secret_type = SecretType::Login;

        if decision == NookWebsiteLoginSaveDecision::Update {
            let LoginSaveTarget::Replace(old_id) = request.target else {
                return Err(NookError::Database(
                    "Login update target does not match the planned secret.".to_owned(),
                ));
            };
            let new_id = nook_core::SecretId::generate()?.to_string();
            self.replace_secret_with_projection_verification(
                super::secrets::SecretReplacementInput {
                    old_id: old_id.to_string(),
                    new_id,
                    secret_type,
                    data: yaml,
                    verification: super::secrets::SecretProjectionVerification::None,
                },
            )
            .await
            .map_err(|_| NookError::Database("Failed to replace the website login.".to_owned()))?;
        } else {
            let id = nook_core::SecretId::generate()?.to_string();
            self.add_secret_inner(super::secrets::SecretAdditionInput {
                id,
                secret_type,
                data: yaml,
            })
            .await
            .map_err(|_| NookError::Database("Failed to create the website login.".to_owned()))?;
        }
        Ok(())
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
            manager.vault.crypto = VaultCryptoState::Unlocked(crypto);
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
    use nook_auth2::DeviceIdentity;
    use nook_companion_core::{
        AuthenticationOutcomeObservation, AuthenticationWorkflowKind, LoginAuthFieldPresence,
        LoginManualCheckpoint, LoginSaveOutcomeObservation, LoginSubmissionOrigin,
        LoginSubmissionPageUrl, LoginSubmissionPresence, LoginSubmissionTransition,
        SubmittedWebsiteLoginSaveRequest,
    };
    use nook_core::{
        LoginSecret, SecretId, SecretType, SecretValue, StoredRecordPayload, VaultCrypto,
    };
    use tsify::Tsify;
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
            SecretId::from_vault_record(id),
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
            "secret_existing_login",
            username,
            password,
        )?;
        manager.vault.crypto = VaultCryptoState::Unlocked(crypto);
        Ok(manager)
    }

    #[wasm_bindgen_test]
    fn save_plans_cover_create_update_already_saved_and_invalid() -> anyhow::Result<()> {
        let mut empty = NookVaultManager::new();
        let keys = nook_core::VaultKeys::generate()?;
        empty.vault.crypto = VaultCryptoState::Unlocked(VaultCrypto::new(&keys.secrets_key)?);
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
            Some("secret_existing_login")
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
            Some("secret_existing_login")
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
        assert!(matches!(
            LoginSaveTarget::from_external("github.com"),
            LoginSaveTarget::Replace(id) if id.as_str() == "github.com"
        ));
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
                    target: LoginSaveTarget::Replace(SecretId::from_vault_record("wrong")),
                })
                .await
                .is_err()
        );

        let keys = nook_core::VaultKeys::generate()?;
        let crypto = VaultCrypto::new(&keys.secrets_key)?;
        let mut empty = NookVaultManager::new();
        empty.vault.crypto = VaultCryptoState::Unlocked(crypto);
        assert!(
            empty
                .commit_matching_login_save(LoginSaveCommitRequest {
                    origin: "https://example.com",
                    username: "alice",
                    password: "new",
                    target: LoginSaveTarget::Replace(SecretId::from_vault_record("unexpected")),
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
        manager.device.identity_private_key = DeviceIdentity::generate()?
            .secret_string()
            .into_inner()
            .into();
        let request = SubmittedWebsiteLoginSaveRequest {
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
            .commit_submitted_website_login_save(&request.into_ts()?)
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
        manager.device.identity_private_key = DeviceIdentity::generate()?
            .secret_string()
            .into_inner()
            .into();
        assert!(manager.ensure_login_save_extension_capability().is_ok());
        assert!(manager.vault.crypto.get().is_ok());
        for transition in [
            LoginSubmissionTransition::None,
            LoginSubmissionTransition::SameDocumentMutation,
        ] {
            let request = SubmittedWebsiteLoginSaveRequest {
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
            assert!(
                manager
                    .commit_submitted_website_login_save(&request.into_ts()?)
                    .await
                    .is_err()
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
        let target = LoginSaveTarget::from_external(replace_secret_id);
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
        let request = request.decode()?;
        match request.evidence.classify()?.eligibility {
            LoginSaveEligibility::Eligible => {}
            LoginSaveEligibility::Waiting
            | LoginSaveEligibility::Rejected
            | LoginSaveEligibility::Expired => {
                return Err(
                    NookError::invariant("Submitted login is not eligible to save.").into(),
                );
            }
        }
        let target = match request.target {
            SubmittedLoginSaveTarget::Create => LoginSaveTarget::Create,
            SubmittedLoginSaveTarget::Replace { secret_id } => LoginSaveTarget::Replace(secret_id),
        };
        let origin = String::from(request.origin);
        self.commit_matching_login_save(LoginSaveCommitRequest {
            origin: &origin,
            username: request.username.as_str(),
            password: request.password.as_str(),
            target,
        })
        .await
        .map_err(Into::into)
    }
}
