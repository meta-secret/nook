//! Bind the browser's requested change to a fresh vault decision before writing.

use super::{
    LoginSaveCommitRequest, LoginSavePlanRequest, LoginSaveTarget, NookError, NookVaultManager,
};
use crate::manager::secrets::{SecretAdditionInput, SecretReplacementInput};
use nook_companion_core::{
    LoginSaveEligibility, SubmittedLoginSaveTarget, SubmittedWebsiteLoginSaveRequest,
};
use nook_core::{
    LoginSecretForm, SecretFormFields, SecretId, SecretPayloadYaml, SecretType,
    WebsiteLoginSaveDecision,
};
use secrecy::{ExposeSecret, ExposeSecretMut};
use std::mem;

/// Private to this effect. The form wipes the login on every rejection and
/// after it is encoded, including when a different vault plan wins the race.
enum LoginSaveIntent {
    Create(LoginSecretForm),
    Replace {
        form: LoginSecretForm,
        requested: SecretId,
    },
}

impl TryFrom<SubmittedWebsiteLoginSaveRequest> for LoginSaveIntent {
    type Error = NookError;

    fn try_from(mut request: SubmittedWebsiteLoginSaveRequest) -> Result<Self, Self::Error> {
        let LoginSaveEligibility::Eligible = request.evidence.classify()?.eligibility else {
            return Err(NookError::invariant(
                "Submitted login is not eligible to save.",
            ));
        };
        let form = LoginSecretForm {
            website_url: request.origin.into(),
            username: request.username.expose_secret().trim().to_owned(),
            password: mem::take(request.password.expose_secret_mut()),
            notes: String::new(),
        };
        Ok(match request.target {
            SubmittedLoginSaveTarget::Create => Self::Create(form),
            SubmittedLoginSaveTarget::Replace { secret_id } => Self::Replace {
                form,
                requested: secret_id,
            },
        })
    }
}

impl From<LoginSaveCommitRequest<'_>> for LoginSaveIntent {
    fn from(request: LoginSaveCommitRequest<'_>) -> Self {
        let form = LoginSecretForm {
            website_url: request.origin.to_owned(),
            username: request.username.trim().to_owned(),
            password: request.password.to_owned(),
            notes: String::new(),
        };
        match request.target {
            LoginSaveTarget::Create => Self::Create(form),
            LoginSaveTarget::Replace(requested) => Self::Replace { form, requested },
        }
    }
}

enum PlannedLoginWrite {
    AlreadySaved,
    Create(SecretPayloadYaml),
    Replace {
        previous: SecretId,
        data: SecretPayloadYaml,
    },
}

impl LoginSaveIntent {
    fn replan(self, manager: &NookVaultManager) -> Result<PlannedLoginWrite, NookError> {
        let form = match &self {
            Self::Create(form) | Self::Replace { form, .. } => form,
        };
        if form.username.is_empty() || form.password.is_empty() {
            return Err(NookError::Database(
                "Login username and password are required.".to_owned(),
            ));
        }
        let decision = manager.login_save_decision(&LoginSavePlanRequest {
            origin: &form.website_url,
            username: &form.username,
            password: &form.password,
        })?;
        match (decision, self) {
            (WebsiteLoginSaveDecision::AlreadySaved { .. }, _) => {
                Ok(PlannedLoginWrite::AlreadySaved)
            }
            (WebsiteLoginSaveDecision::Invalid, _) => Err(NookError::Database(
                "Captured login is not valid to save.".to_owned(),
            )),
            (WebsiteLoginSaveDecision::Update { secret_id }, Self::Replace { form, requested })
                if secret_id == requested =>
            {
                Ok(PlannedLoginWrite::Replace {
                    previous: secret_id,
                    data: Self::encode(form)?,
                })
            }
            (WebsiteLoginSaveDecision::Update { .. }, _) => Err(NookError::Database(
                "Login update target does not match the planned secret.".to_owned(),
            )),
            (WebsiteLoginSaveDecision::Create, Self::Create(form)) => {
                Ok(PlannedLoginWrite::Create(Self::encode(form)?))
            }
            (WebsiteLoginSaveDecision::Create, Self::Replace { .. }) => Err(NookError::Database(
                "Login create must not target an existing secret.".to_owned(),
            )),
        }
    }

    fn encode(form: LoginSecretForm) -> Result<SecretPayloadYaml, NookError> {
        SecretPayloadYaml::try_from(&SecretFormFields::Login(form))
            .map_err(crate::manager::ManagerError::LoginForm)
            .map_err(NookError::from)
    }
}

impl PlannedLoginWrite {
    async fn commit(self, manager: &mut NookVaultManager) -> Result<(), NookError> {
        match self {
            Self::AlreadySaved => Ok(()),
            Self::Create(data) => manager
                .add_secret_inner(SecretAdditionInput {
                    id: SecretId::generate()?.into(),
                    secret_type: SecretType::Login,
                    data,
                })
                .await
                .map_err(|source| {
                    NookError::from(crate::manager::ManagerError::CreateLogin(Box::new(source)))
                }),
            Self::Replace { previous, data } => manager
                .replace_secret_with_projection_verification(SecretReplacementInput {
                    new_id: SecretId::generate()?.into(),
                    content: nook_core::SecretReplacementContent::Ordinary {
                        old_id: previous.into(),
                        secret_type: SecretType::Login,
                        data,
                    },
                })
                .await
                .map_err(|source| {
                    NookError::from(crate::manager::ManagerError::ReplaceLogin(Box::new(source)))
                }),
        }
    }
}

impl NookVaultManager {
    pub(super) async fn commit_matching_login_save(
        &mut self,
        request: LoginSaveCommitRequest<'_>,
    ) -> Result<(), NookError> {
        LoginSaveIntent::from(request)
            .replan(self)?
            .commit(self)
            .await
    }

    pub(super) async fn commit_submitted_login(
        &mut self,
        request: SubmittedWebsiteLoginSaveRequest,
    ) -> Result<(), NookError> {
        LoginSaveIntent::try_from(request)?
            .replan(self)?
            .commit(self)
            .await
    }
}
