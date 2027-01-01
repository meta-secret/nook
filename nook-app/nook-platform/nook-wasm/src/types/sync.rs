#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use super::{NookError, NookJoinRequest, NookSecretRecord, NookVaultManager, NookVaultMember};
use crate::TypedOutput;
use nook_core::OnboardingType;
use nook_core::{
    EnrollmentProvider, EnrollmentProviderDataRef, EnrollmentProviders, GithubEnrollmentToken,
    OAuthFileEnrollment, OAuthFilePreset, PersonalEnrollmentProvider,
    PersonalEnrollmentProviderData, ProviderCredentialReadiness, ProviderDraft, ProviderKind,
    ProviderSecretText, SharedEnrollmentProvider, SharedEnrollmentProviderData,
};
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, derive_more::From)]
pub struct NookEnrollmentProvider(nook_core::EnrollmentProvider);

#[wasm_bindgen]
impl NookEnrollmentProvider {
    #[wasm_bindgen]
    #[must_use]
    pub fn local() -> Self {
        Self(EnrollmentProvider::from(PersonalEnrollmentProvider::local()))
    }

    /// A blank token is refused with its validation key.
    #[wasm_bindgen]
    pub fn github(repo: String, pat: String) -> Result<Self, crate::NookRejection> {
        Ok(Self(EnrollmentProvider::from(
            PersonalEnrollmentProvider::github(
                GithubEnrollmentToken::Included {
                    pat: ProviderSecretText::try_from(pat)?,
                },
                repo,
            ),
        )))
    }

    #[wasm_bindgen]
    #[must_use]
    pub fn shared_provider_grant(joiner_identity: String, storage_target_id: String) -> Self {
        Self(EnrollmentProvider::from(
            SharedEnrollmentProvider::google_drive(joiner_identity, storage_target_id),
        ))
    }

    #[wasm_bindgen]
    #[must_use]
    pub fn icloud_shared(joiner_identity: String, storage_target_id: String) -> Self {
        Self(EnrollmentProvider::from(SharedEnrollmentProvider::icloud(
            joiner_identity,
            storage_target_id,
        )))
    }

    #[wasm_bindgen(getter, js_name = "type")]

    pub fn provider_type(&self) -> Result<tsify::Ts<ProviderKind>, crate::NookRejection> {
        let Self(provider) = self;
        let result = match EnrollmentProviderDataRef::from(provider) {
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::Local) => {
                ProviderKind::Local
            }
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::Github {
                ..
            }) => ProviderKind::Github,
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::OauthFile(
                OAuthFileEnrollment::GoogleDrive { .. },
            ))
            | EnrollmentProviderDataRef::Shared(SharedEnrollmentProviderData::GoogleDrive {
                ..
            }) => ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive),
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::OauthFile(
                OAuthFileEnrollment::ICloud { .. },
            ))
            | EnrollmentProviderDataRef::Shared(SharedEnrollmentProviderData::ICloud { .. }) => {
                ProviderKind::OauthFile(OAuthFilePreset::ICloud)
            }
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::S3(_)) => {
                ProviderKind::S3
            }
        };
        Ok(result.encode()?)
    }

    #[wasm_bindgen(getter, js_name = isSharedProviderGrant)]
    #[must_use]
    pub fn is_shared_provider_grant(&self) -> bool {
        matches!(self.0, EnrollmentProvider::SharedProviderGrant(_))
    }

    #[wasm_bindgen(getter, js_name = onboardingType)]
    #[must_use]
    pub fn onboarding_type(&self) -> nook_core::OnboardingType {
        let Self(provider) = self;
        OnboardingType::from(provider)
    }

    #[wasm_bindgen(getter, js_name = githubPat)]
    pub fn github_pat(&self) -> Result<String, crate::NookRejection> {
        let Self(provider) = self;
        match EnrollmentProviderDataRef::from(provider) {
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::Github {
                token: GithubEnrollmentToken::Included { pat },
                ..
            }) => Ok(pat.expose().to_owned()),
            _ => Err(NookError::invariant("enrollment provider carries no GitHub token").into()),
        }
    }

    #[wasm_bindgen(getter, js_name = githubRepo)]
    pub fn github_repo(&self) -> Result<String, crate::NookRejection> {
        let Self(provider) = self;
        match EnrollmentProviderDataRef::from(provider) {
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::Github {
                repo,
                ..
            }) => Ok(repo.clone()),
            _ => Err(NookError::invariant("enrollment provider is not GitHub").into()),
        }
    }

    /// The S3 connection a joiner saves from an invite carrying one: the
    /// inviter's location and key, validated again field by field.
    #[wasm_bindgen(getter, js_name = s3Configuration)]
    pub fn s3_configuration(
        &self,
    ) -> Result<tsify::Ts<nook_core::S3Connection>, crate::NookRejection> {
        let connection = nook_core::S3Connection::try_from(&self.0)?;
        Ok(connection.encode()?)
    }

    /// The draft the invite gives the joiner: the provider complete for a
    /// personal code, the shared target awaiting the joiner's own sign-in
    /// for a grant.
    #[wasm_bindgen]
    pub fn provider_draft(&self) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
        let draft = ProviderDraft::try_from(&self.0)?;
        Ok(draft.encode()?)
    }

    /// Credential readiness for the invite screen, without exposing the provider's credentials.
    #[wasm_bindgen(getter, js_name = credentialReadiness)]
    pub fn credential_readiness(
        &self,
    ) -> Result<tsify::Ts<nook_core::ProviderCredentialReadiness>, crate::NookRejection> {
        let draft = ProviderDraft::try_from(&self.0)?;
        Ok(ProviderCredentialReadiness::from(draft).encode()?)
    }

    #[wasm_bindgen(getter, js_name = oauthPreset)]
    pub fn oauth_preset(&self) -> Result<String, crate::NookRejection> {
        let Self(provider) = self;
        match EnrollmentProviderDataRef::from(provider) {
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::OauthFile(
                OAuthFileEnrollment::GoogleDrive { .. },
            ))
            | EnrollmentProviderDataRef::Shared(SharedEnrollmentProviderData::GoogleDrive {
                ..
            }) => Ok("google-drive".to_owned()),
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::OauthFile(
                OAuthFileEnrollment::ICloud { .. },
            ))
            | EnrollmentProviderDataRef::Shared(SharedEnrollmentProviderData::ICloud { .. }) => {
                Ok("icloud".to_owned())
            }
            EnrollmentProviderDataRef::Personal(
                PersonalEnrollmentProviderData::Local
                | PersonalEnrollmentProviderData::Github { .. }
                | PersonalEnrollmentProviderData::S3(_),
            ) => Err(NookError::invariant("enrollment provider does not use OAuth").into()),
        }
    }

    #[wasm_bindgen(getter, js_name = oauthAccessToken)]
    pub fn oauth_access_token(&self) -> Result<String, crate::NookRejection> {
        let Self(provider) = self;
        match EnrollmentProviderDataRef::from(provider) {
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::OauthFile(
                OAuthFileEnrollment::GoogleDrive { access_token, .. },
            )) => Ok(access_token.expose().to_owned()),
            EnrollmentProviderDataRef::Personal(PersonalEnrollmentProviderData::OauthFile(
                OAuthFileEnrollment::ICloud { web_auth_token, .. },
            )) => Ok(web_auth_token.expose().to_owned()),
            EnrollmentProviderDataRef::Personal(
                PersonalEnrollmentProviderData::Local
                | PersonalEnrollmentProviderData::Github { .. }
                | PersonalEnrollmentProviderData::S3(_),
            )
            | EnrollmentProviderDataRef::Shared(_) => Err(NookError::invariant(
                "enrollment provider does not carry an OAuth access token",
            )
            .into()),
        }
    }

    #[wasm_bindgen(getter, js_name = sharedJoinerIdentityKind)]
    pub fn shared_joiner_identity_kind(&self) -> Result<js_sys::JsString, crate::NookRejection> {
        let Self(provider) = self;
        match EnrollmentProviderDataRef::from(provider) {
            EnrollmentProviderDataRef::Shared(SharedEnrollmentProviderData::GoogleDrive {
                joiner_identity_kind: nook_auth2::JoinerIdentityKind::Email,
                ..
            }) => Ok("email".into()),
            _ => Err(NookError::invariant(
                "enrollment provider does not require a shared joiner identity",
            )
            .into()),
        }
    }

    #[wasm_bindgen(getter, js_name = sharedJoinerIdentity)]
    pub fn shared_joiner_identity(&self) -> Result<String, crate::NookRejection> {
        let Self(provider) = self;
        match EnrollmentProviderDataRef::from(provider) {
            EnrollmentProviderDataRef::Shared(
                SharedEnrollmentProviderData::GoogleDrive {
                    joiner_identity, ..
                }
                | SharedEnrollmentProviderData::ICloud {
                    joiner_identity, ..
                },
            ) => Ok(joiner_identity.clone()),
            _ => Err(NookError::invariant(
                "enrollment provider does not carry a shared joiner identity",
            )
            .into()),
        }
    }

    #[wasm_bindgen(getter, js_name = sharedStorageTargetId)]
    pub fn shared_storage_target_id(&self) -> Result<String, crate::NookRejection> {
        let Self(provider) = self;
        match EnrollmentProviderDataRef::from(provider) {
            EnrollmentProviderDataRef::Shared(
                SharedEnrollmentProviderData::GoogleDrive {
                    storage_target_id, ..
                }
                | SharedEnrollmentProviderData::ICloud {
                    storage_target_id, ..
                },
            ) => Ok(storage_target_id.clone()),
            EnrollmentProviderDataRef::Personal(_) => Err(NookError::invariant(
                "enrollment provider is not a shared provider grant",
            )
            .into()),
        }
    }
}

#[wasm_bindgen]
pub struct NookEnrollmentIssueInput {
    providers: EnrollmentProviders,
    keyring_id: String,
    keyring_label: String,
    entry_id: String,
    issued_at: String,
}

#[wasm_bindgen]
impl NookEnrollmentIssueInput {
    /// An invitation into one keyring through the given provider mounts,
    /// in the inviter's order. An invite needs at least one.
    #[wasm_bindgen]
    pub fn for_keyring(
        providers: Vec<NookEnrollmentProvider>,
        keyring_id: String,
        keyring_label: String,
        entry_id: String,
        issued_at: String,
    ) -> Result<Self, crate::NookRejection> {
        let providers = EnrollmentProviders::try_from(
            providers
                .into_iter()
                .map(|provider| provider.0)
                .collect::<Vec<_>>(),
        )?;
        Ok(Self {
            providers,
            keyring_id,
            keyring_label,
            entry_id,
            issued_at,
        })
    }

    pub(crate) fn check_drive_recipient(
        &self,
        account: &nook_core::AuthorizedAccountEmail,
    ) -> Result<(), nook_core::EnrollmentError> {
        nook_core::DriveInvite::check_recipient(&self.providers, account)
    }

    /// The issue input with the invite a member just recorded.
    pub(crate) fn to_core(
        &self,
        invite: nook_core::EnrollmentInvite,
    ) -> Result<nook_core::EnrollmentIssueInput, nook_core::EnrollmentError> {
        Ok(nook_core::EnrollmentIssueInput {
            invite,
            providers: self.providers.clone(),
            keyring: nook_core::EnrollmentKeyringTarget {
                keyring_id: nook_core::KeyringId::parse(&self.keyring_id).map_err(|_| {
                    nook_core::EnrollmentError::MissingField {
                        field: nook_core::EnrollmentField::KeyringId,
                    }
                })?,
                label: self.keyring_label.clone(),
            },
            entry_id: self.entry_id.clone(),
            issued_at: self.issued_at.clone(),
        })
    }

    #[wasm_bindgen(getter)]
    pub fn providers(&self) -> Vec<NookEnrollmentProvider> {
        self.providers
            .iter()
            .cloned()
            .map(NookEnrollmentProvider::from)
            .collect()
    }

    #[wasm_bindgen(getter, js_name = entryId)]
    pub fn entry_id(&self) -> String {
        self.entry_id.clone()
    }

    #[wasm_bindgen(getter, js_name = issuedAt)]
    pub fn issued_at(&self) -> String {
        self.issued_at.clone()
    }
}

#[wasm_bindgen]
pub struct NookDecryptedEnrollmentPayload {
    providers: EnrollmentProviders,
    keyring_id: String,
    keyring_label: String,
    entry_id: String,
    issued_at: String,
}

impl From<nook_core::DecryptedEnrollmentPayload> for NookDecryptedEnrollmentPayload {
    fn from(payload: nook_core::DecryptedEnrollmentPayload) -> Self {
        Self {
            providers: payload.providers,
            keyring_id: payload.keyring.keyring_id.to_string(),
            keyring_label: payload.keyring.label,
            entry_id: payload.entry_id,
            issued_at: payload.issued_at,
        }
    }
}

#[wasm_bindgen]
impl NookDecryptedEnrollmentPayload {
    /// Every provider the invite carries, in the inviter's order.
    #[wasm_bindgen(getter)]
    pub fn providers(&self) -> Vec<NookEnrollmentProvider> {
        self.providers
            .iter()
            .cloned()
            .map(NookEnrollmentProvider::from)
            .collect()
    }

    #[wasm_bindgen(getter, js_name = keyringId)]
    pub fn keyring_id(&self) -> String {
        self.keyring_id.clone()
    }

    #[wasm_bindgen(getter, js_name = keyringLabel)]
    pub fn keyring_label(&self) -> String {
        self.keyring_label.clone()
    }

    #[wasm_bindgen(getter, js_name = entryId)]
    pub fn entry_id(&self) -> String {
        self.entry_id.clone()
    }

    #[wasm_bindgen(getter, js_name = issuedAt)]
    pub fn issued_at(&self) -> String {
        self.issued_at.clone()
    }
}

#[derive(Clone, Copy)]
enum VaultSyncAccessAssessment {
    NotAssessed,
    Assessed(nook_core::VaultAccessStatus),
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookVaultSyncResult {
    changed: bool,
    access_status: VaultSyncAccessAssessment,
    secrets: Vec<NookSecretRecord>,
    pending_joins: Vec<NookJoinRequest>,
    vault_members: Vec<NookVaultMember>,
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookVaultSyncAccessState {
    NotAssessed,
    Assessed,
}

impl From<nook_core::VaultAccessStatus> for NookVaultSyncResult {
    fn from(status: nook_core::VaultAccessStatus) -> Self {
        Self {
            changed: true,
            access_status: VaultSyncAccessAssessment::Assessed(status),
            secrets: Vec::new(),
            pending_joins: Vec::new(),
            vault_members: Vec::new(),
        }
    }
}

#[wasm_bindgen]
impl NookVaultSyncResult {
    #[wasm_bindgen(getter)]
    pub fn changed(&self) -> bool {
        self.changed
    }

    #[wasm_bindgen(getter, js_name = accessState)]
    pub fn access_state(&self) -> NookVaultSyncAccessState {
        match self.access_status {
            VaultSyncAccessAssessment::NotAssessed => NookVaultSyncAccessState::NotAssessed,
            VaultSyncAccessAssessment::Assessed(_) => NookVaultSyncAccessState::Assessed,
        }
    }

    #[wasm_bindgen(getter, js_name = accessStatus)]
    pub fn access_status(&self) -> Result<nook_core::VaultAccessStatus, crate::NookRejection> {
        match self.access_status {
            VaultSyncAccessAssessment::NotAssessed => {
                Err(NookError::invariant("vault access was not assessed").into())
            }
            VaultSyncAccessAssessment::Assessed(status) => Ok(status),
        }
    }

    #[wasm_bindgen(getter)]
    pub fn secrets(&self) -> Vec<NookSecretRecord> {
        self.secrets.clone()
    }

    #[wasm_bindgen(getter, js_name = pendingJoins)]
    pub fn pending_joins(&self) -> Vec<NookJoinRequest> {
        self.pending_joins.clone()
    }

    #[wasm_bindgen(getter, js_name = vaultMembers)]
    pub fn vault_members(&self) -> Vec<NookVaultMember> {
        self.vault_members.clone()
    }

    pub(crate) fn unchanged() -> Self {
        Self {
            changed: false,
            access_status: VaultSyncAccessAssessment::NotAssessed,
            secrets: Vec::new(),
            pending_joins: Vec::new(),
            vault_members: Vec::new(),
        }
    }

    pub(crate) fn session(manager: &NookVaultManager, changed: bool) -> Result<Self, NookError> {
        Ok(Self {
            changed,
            access_status: VaultSyncAccessAssessment::NotAssessed,
            secrets: Vec::new(),
            pending_joins: manager.pending_joins().unwrap_or_default(),
            vault_members: manager.vault_members().unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::OnboardingType;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    fn enrollment_provider_projects_personal_and_shared_variants()
    -> Result<(), crate::NookRejection> {
        use nook_core::{
            DraftStorageConnection, IsoTimestamp, OAuthAccountIdentity, ProviderDraftGap,
            StorageConnection,
        };
        let local = NookEnrollmentProvider::local();
        assert_eq!(local.provider_type()?.to_rust()?, ProviderKind::Local);
        assert!(!local.is_shared_provider_grant());
        assert!(matches!(
            local.onboarding_type(),
            OnboardingType::PersonalCredentialTransfer
        ));
        assert!(local.github_pat().is_err());
        assert_eq!(local.provider_draft()?.to_rust()?, ProviderDraft::Local {});

        let github = NookEnrollmentProvider::github("owner-repo".into(), "pat".into())?;
        assert_eq!(github.provider_type()?.to_rust()?, ProviderKind::Github);
        assert_eq!(github.github_repo()?, "owner-repo");
        assert_eq!(github.github_pat()?, "pat");
        assert!(github.oauth_preset().is_err());
        assert_eq!(
            github.credential_readiness()?.to_rust()?,
            nook_core::ProviderCredentialReadiness::Ready
        );
        let requires_token = NookEnrollmentProvider::from(EnrollmentProvider::from(
            PersonalEnrollmentProvider::github(
                GithubEnrollmentToken::JoinerProvides,
                "owner-repo".into(),
            ),
        ));
        assert_eq!(
            requires_token.credential_readiness()?.to_rust()?,
            nook_core::ProviderCredentialReadiness::Required(
                nook_core::ProviderDraftGap::GithubToken
            )
        );
        assert!(NookEnrollmentProvider::github("repo".into(), " ".into()).is_err());

        // A companion code carries the shared Drive folder it connects through.
        let oauth = NookEnrollmentProvider::from(EnrollmentProvider::from(
            PersonalEnrollmentProvider::from(OAuthFileEnrollment::GoogleDrive {
                access_token: ProviderSecretText::try_from("access-token".to_owned())?,
                expires_at: IsoTimestamp::parse("2030-01-01T00:00:00Z")?,
                account: OAuthAccountIdentity::Email("owner@example.com".into()),
                folder_id: "folder-1".into(),
            }),
        ));
        assert_eq!(
            oauth.provider_type()?.to_rust()?,
            ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive)
        );
        assert_eq!(oauth.oauth_preset()?, "google-drive");
        assert_eq!(oauth.oauth_access_token()?, "access-token");
        assert!(matches!(
            DraftStorageConnection::from(oauth.provider_draft()?.to_rust()?),
            DraftStorageConnection::Ready {
                connection: StorageConnection::GoogleDrive { .. }
            }
        ));

        let drive =
            NookEnrollmentProvider::shared_provider_grant("joiner".into(), "folder-1".into());
        assert!(drive.is_shared_provider_grant());
        assert_eq!(drive.oauth_preset()?, "google-drive");
        assert_eq!(drive.shared_joiner_identity_kind()?, "email");
        assert_eq!(drive.shared_joiner_identity()?, "joiner");
        assert_eq!(drive.shared_storage_target_id()?, "folder-1");
        assert!(drive.oauth_access_token().is_err());
        assert_eq!(
            DraftStorageConnection::from(drive.provider_draft()?.to_rust()?),
            DraftStorageConnection::Incomplete {
                gap: ProviderDraftGap::OAuthSignIn
            }
        );

        let icloud =
            NookEnrollmentProvider::icloud_shared("member@icloud.com".into(), "share-1".into());
        assert_eq!(icloud.oauth_preset()?, "icloud");
        assert_eq!(icloud.shared_storage_target_id()?, "share-1");
        assert_eq!(icloud.shared_joiner_identity()?, "member@icloud.com");
        // A grant whose share is not one gives the joiner no draft.
        assert!(icloud.provider_draft().is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn enrollment_inputs_keep_typed_values() -> anyhow::Result<()> {
        let invite = || -> anyhow::Result<nook_core::EnrollmentInvite> {
            Ok(nook_core::EnrollmentInvite {
                invite_id: nook_core::KeyringInviteId::generate()?,
                signing_seed: nook_core::InviteSigningSeed::generate()?,
                vaults: Vec::new(),
            })
        };
        let provider = NookEnrollmentProvider::github("repo".into(), "pat".into())
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert!(
            NookEnrollmentIssueInput::for_keyring(
                Vec::new(),
                nook_core::KeyringId::generate()?.to_string(),
                "Personal".into(),
                "entry-0".into(),
                "2026-01-01".into(),
            )
            .is_err()
        );
        let malformed = NookEnrollmentIssueInput::for_keyring(
            vec![provider.clone()],
            "not-an-identity".into(),
            "Personal".into(),
            "entry-1".into(),
            "2026-01-01".into(),
        )
        .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert_eq!(malformed.entry_id(), "entry-1");
        assert_eq!(malformed.issued_at(), "2026-01-01");
        assert!(matches!(
            malformed.to_core(invite()?),
            Err(nook_core::EnrollmentError::MissingField {
                field: nook_core::EnrollmentField::KeyringId
            })
        ));
        let keyring_id = nook_core::KeyringId::generate()?;
        let named = NookEnrollmentIssueInput::for_keyring(
            vec![provider, NookEnrollmentProvider::local()],
            keyring_id.to_string(),
            "Personal".into(),
            "entry-2".into(),
            "2026-01-02".into(),
        )
        .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert_eq!(named.providers().len(), 2);
        assert_eq!(named.to_core(invite()?)?.keyring.keyring_id, keyring_id);
        assert_eq!(named.to_core(invite()?)?.keyring.label, "Personal");

        let NookEnrollmentProvider(local) = NookEnrollmentProvider::local();
        let payload = NookDecryptedEnrollmentPayload::from(nook_core::DecryptedEnrollmentPayload {
            providers: EnrollmentProviders::from(local),
            keyring: nook_core::EnrollmentKeyringTarget {
                keyring_id: keyring_id.clone(),
                label: "Family".into(),
            },
            entry_id: "entry-3".into(),
            issued_at: "2026-01-03".into(),
            invite: invite()?,
        });
        assert_eq!(payload.keyring_label(), "Family");
        assert_eq!(payload.keyring_id(), keyring_id.to_string());
        assert_eq!(payload.entry_id(), "entry-3");
        assert_eq!(payload.issued_at(), "2026-01-03");
        let [provider] = payload
            .providers()
            .try_into()
            .map_err(|_| anyhow::anyhow!("the payload carries its one provider"))?;
        assert!(matches!(
            provider.onboarding_type(),
            OnboardingType::PersonalCredentialTransfer
        ));

        Ok(())
    }
}
