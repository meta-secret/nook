#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Typed service-worker response boundary for website login-save offers.

use crate::LoginSaveSelectionError;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Tsify, Deserialize)]
#[serde(try_from = "u32")]
#[tsify(type = "0 | 1")]
#[repr(u32)]
pub enum WebsiteLoginSaveOfferDecision {
    Create = 0,
    Update = 1,
}

impl Serialize for WebsiteLoginSaveOfferDecision {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(*self as u32)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("login-save offer decision is not supported")]
pub struct UnsupportedLoginSaveOfferDecision;

impl TryFrom<u32> for WebsiteLoginSaveOfferDecision {
    type Error = UnsupportedLoginSaveOfferDecision;
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(Self::Create),
            1 => Ok(Self::Update),
            _ => Err(UnsupportedLoginSaveOfferDecision),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct WebsiteLoginSaveOffer {
    offer_id: String,
    decision: WebsiteLoginSaveOfferDecision,
    vault_store_id: String,
    vault_name: String,
    baseline: crate::LoginSaveCaptureBaseline,
    selection: crate::LoginSaveCaptureSelection,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(
    deny_unknown_fields,
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum WebsiteLoginSaveOfferResponse {
    OfferAvailable { offer: WebsiteLoginSaveOffer },
    NotRequired {},
    Locked {},
    Unavailable {},
    Rejected { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("website login-save offer response is malformed")]
pub enum WebsiteLoginSaveOfferResponseDecodeError {
    Malformed,
    Selection(#[from] LoginSaveSelectionError),
}

impl WebsiteLoginSaveOffer {
    fn validate(&self) -> Result<(), WebsiteLoginSaveOfferResponseDecodeError> {
        self.selection.validate_baseline(&self.baseline)?;
        if self.offer_id.trim().is_empty()
            || self.vault_store_id.trim().is_empty()
            || self.vault_name.trim().is_empty()
        {
            return Err(WebsiteLoginSaveOfferResponseDecodeError::Malformed);
        }
        Ok(())
    }
}

impl WebsiteLoginSaveOfferResponse {
    pub fn validate(
        self,
    ) -> Result<WebsiteLoginSaveOfferResponse, WebsiteLoginSaveOfferResponseDecodeError> {
        match &self {
            WebsiteLoginSaveOfferResponse::OfferAvailable { offer } => {
                offer.validate()?;
                Ok(self)
            }
            WebsiteLoginSaveOfferResponse::NotRequired {}
            | WebsiteLoginSaveOfferResponse::Locked {}
            | WebsiteLoginSaveOfferResponse::Unavailable {} => Ok(self),
            WebsiteLoginSaveOfferResponse::Rejected { reason } if !reason.trim().is_empty() => {
                Ok(self)
            }
            WebsiteLoginSaveOfferResponse::Rejected { .. } => {
                Err(WebsiteLoginSaveOfferResponseDecodeError::Malformed)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(
    deny_unknown_fields,
    tag = "state",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum WebsiteLoginSavePendingAvailable {
    Unavailable {
        ok: bool,
    },
    Available {
        ok: bool,
        offer: Box<WebsiteLoginSaveOffer>,
    },
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct WebsiteLoginSavePendingRejected {
    ok: bool,
    reason: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(untagged)]
pub enum WebsiteLoginSavePendingResponse {
    Available(WebsiteLoginSavePendingAvailable),
    Rejected(WebsiteLoginSavePendingRejected),
}

impl WebsiteLoginSavePendingResponse {
    pub fn validate(
        self,
    ) -> Result<WebsiteLoginSavePendingResponse, WebsiteLoginSaveOfferResponseDecodeError> {
        match &self {
            WebsiteLoginSavePendingResponse::Available(
                WebsiteLoginSavePendingAvailable::Unavailable { ok: true },
            ) => Ok(self),
            WebsiteLoginSavePendingResponse::Available(
                WebsiteLoginSavePendingAvailable::Available { ok: true, offer },
            ) => {
                offer.validate()?;
                Ok(self)
            }
            WebsiteLoginSavePendingResponse::Rejected(WebsiteLoginSavePendingRejected {
                ok: false,
                reason,
            }) if !reason.trim().is_empty() => Ok(self),
            WebsiteLoginSavePendingResponse::Available(_)
            | WebsiteLoginSavePendingResponse::Rejected(_) => {
                Err(WebsiteLoginSaveOfferResponseDecodeError::Malformed)
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize, Tsify)]
#[serde(deny_unknown_fields, tag = "kind", rename_all = "kebab-case")]
pub enum WebsiteLoginSaveActionResponse {
    Completed {},
    Rejected { reason: String },
}

impl WebsiteLoginSaveActionResponse {
    pub fn validate(
        self,
    ) -> Result<WebsiteLoginSaveActionResponse, WebsiteLoginSaveOfferResponseDecodeError> {
        match &self {
            WebsiteLoginSaveActionResponse::Completed {} => Ok(self),
            WebsiteLoginSaveActionResponse::Rejected { reason } if !reason.trim().is_empty() => {
                Ok(self)
            }
            WebsiteLoginSaveActionResponse::Rejected { .. } => {
                Err(WebsiteLoginSaveOfferResponseDecodeError::Malformed)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LoginCapturedFieldIndex;
    use crate::LoginSaveCaptureSelection;
    use crate::LoginSaveCaptureSource;
    use crate::credential_fill::field::{CredentialFieldPosition, Index};
    use crate::{
        AuthenticationWorkflowKind, LoginAuthFieldPresence, LoginSaveCaptureBaseline,
        LoginSubmissionPageUrl,
    };
    struct Fixture;
    impl Fixture {
        fn offer(decision: WebsiteLoginSaveOfferDecision) -> anyhow::Result<WebsiteLoginSaveOffer> {
            Ok(WebsiteLoginSaveOffer {
                offer_id: "offer".to_owned(),
                decision,
                vault_store_id: "vault".to_owned(),
                vault_name: "Personal".to_owned(),
                selection: LoginSaveCaptureSelection::SubmittedLogin {
                    username_field_index: LoginCapturedFieldIndex::from(Index::ZERO),
                    password_field_index: LoginCapturedFieldIndex::from(Index::ONE),
                },
                baseline: LoginSaveCaptureBaseline {
                    source: LoginSaveCaptureSource::SubmittedLogin,
                    submitted_at: serde_json::from_str("1000")?,
                    submitted_url: LoginSubmissionPageUrl::try_from(
                        "https://example.test/login".to_owned(),
                    )?,
                    captured_workflow: AuthenticationWorkflowKind::Login,
                    initial_auth_fields: LoginAuthFieldPresence::Present,
                    controls: Vec::new(),
                },
            })
        }
    }
    #[test]
    fn preserves_save_decisions_and_capture_baseline_across_offer_and_pending() -> anyhow::Result<()>
    {
        for (decision, wire) in [
            (WebsiteLoginSaveOfferDecision::Create, 0_u32),
            (WebsiteLoginSaveOfferDecision::Update, 1_u32),
        ] {
            assert_eq!(
                serde_json::from_str::<u32>(&serde_json::to_string(&decision)?)?,
                wire
            );
            let offer = Fixture::offer(decision)?;
            let response = WebsiteLoginSaveOfferResponse::OfferAvailable {
                offer: offer.clone(),
            };
            let encoded = serde_json::to_string(&response)?;
            let decoded: WebsiteLoginSaveOfferResponse = serde_json::from_str(&encoded)?;
            assert_eq!(decoded.validate()?, response);
            let pending = WebsiteLoginSavePendingResponse::Available(
                WebsiteLoginSavePendingAvailable::Available {
                    ok: true,
                    offer: Box::new(offer),
                },
            );
            let encoded = serde_json::to_string(&pending)?;
            let decoded: WebsiteLoginSavePendingResponse = serde_json::from_str(&encoded)?;
            assert_eq!(decoded.validate()?, pending);
        }
        Ok(())
    }
    #[test]
    fn rejects_blank_offer_metadata_and_missing_capture_baseline() -> anyhow::Result<()> {
        let valid = Fixture::offer(WebsiteLoginSaveOfferDecision::Create)?;
        let mut offer = valid.clone();
        offer.offer_id.clear();
        assert!(
            WebsiteLoginSaveOfferResponse::OfferAvailable { offer }
                .validate()
                .is_err()
        );
        let mut offer = valid.clone();
        offer.vault_store_id.clear();
        assert!(
            WebsiteLoginSaveOfferResponse::OfferAvailable { offer }
                .validate()
                .is_err()
        );
        let mut offer = valid;
        offer.vault_name = " ".to_owned();
        assert!(
            WebsiteLoginSaveOfferResponse::OfferAvailable { offer }
                .validate()
                .is_err()
        );
        assert!(serde_json::from_str::<WebsiteLoginSaveOfferResponse>(r#"{"kind":"offer-available","offer":{"offerId":"offer","decision":0,"vaultStoreId":"vault","vaultName":"Personal"}}"#).is_err());
        assert!(WebsiteLoginSaveOfferDecision::try_from(2).is_err());
        Ok(())
    }
    #[test]
    fn pending_and_action_variants_remain_closed_and_consistent() -> anyhow::Result<()> {
        for response in [
            WebsiteLoginSaveOfferResponse::NotRequired {},
            WebsiteLoginSaveOfferResponse::Locked {},
            WebsiteLoginSaveOfferResponse::Unavailable {},
            WebsiteLoginSaveOfferResponse::Rejected {
                reason: "failed".to_owned(),
            },
        ] {
            let encoded = serde_json::to_string(&response)?;
            let decoded: WebsiteLoginSaveOfferResponse = serde_json::from_str(&encoded)?;
            assert_eq!(decoded.validate()?, response);
        }
        let valid = WebsiteLoginSavePendingResponse::Available(
            WebsiteLoginSavePendingAvailable::Unavailable { ok: true },
        );
        let encoded = serde_json::to_string(&valid)?;
        assert_eq!(
            serde_json::from_str::<WebsiteLoginSavePendingResponse>(&encoded)?.validate()?,
            valid
        );
        assert!(
            WebsiteLoginSavePendingResponse::Available(
                WebsiteLoginSavePendingAvailable::Unavailable { ok: false }
            )
            .validate()
            .is_err()
        );
        assert!(
            WebsiteLoginSavePendingResponse::Rejected(WebsiteLoginSavePendingRejected {
                ok: true,
                reason: "failed".to_owned()
            })
            .validate()
            .is_err()
        );
        assert!(
            WebsiteLoginSaveActionResponse::Rejected {
                reason: " ".to_owned()
            }
            .validate()
            .is_err()
        );
        assert!(
            serde_json::from_str::<WebsiteLoginSaveActionResponse>(
                r#"{"kind":"completed","reason":"contradiction"}"#
            )
            .is_err()
        );
        assert!(
            serde_json::from_str::<WebsiteLoginSaveOfferResponse>(
                r#"{"kind":"locked","offer":{}}"#
            )
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn offer_selection_rejects_conflicting_source_duplicate_and_unbounded_indices()
    -> anyhow::Result<()> {
        use std::error::Error;
        let valid = Fixture::offer(WebsiteLoginSaveOfferDecision::Create)?;
        for selection in [
            LoginSaveCaptureSelection::ExplicitAuthentication,
            LoginSaveCaptureSelection::SubmittedLogin {
                username_field_index: LoginCapturedFieldIndex::from(Index::ZERO),
                password_field_index: LoginCapturedFieldIndex::from(Index::ZERO),
            },
            LoginSaveCaptureSelection::SubmittedLogin {
                username_field_index: LoginCapturedFieldIndex::from(Index::ZERO),
                password_field_index: LoginCapturedFieldIndex::from(Index::from(
                    CredentialFieldPosition::SCOPE_LIMIT,
                )),
            },
        ] {
            let mut offer = valid.clone();
            offer.selection = selection;
            let response = WebsiteLoginSaveOfferResponse::OfferAvailable {
                offer: offer.clone(),
            };
            let Err(error) = response.validate() else {
                anyhow::bail!("invalid login-save selection accepted");
            };
            let Some(cause) = error
                .source()
                .and_then(|source| source.downcast_ref::<LoginSaveSelectionError>())
            else {
                anyhow::bail!("selection cause missing");
            };
            if matches!(cause, LoginSaveSelectionError::OutOfScope(_)) {
                assert!(
                    cause
                        .source()
                        .is_some_and(<dyn Error + 'static>::is::<crate::LoginObservationError>)
                );
            }
            assert_eq!(
                error.to_string(),
                "website login-save offer response is malformed"
            );
            let pending = WebsiteLoginSavePendingResponse::Available(
                WebsiteLoginSavePendingAvailable::Available {
                    ok: true,
                    offer: Box::new(offer),
                },
            );
            assert_eq!(pending.validate(), Err(error));
        }
        let mut wire = serde_json::to_value(valid)?;
        wire.as_object_mut()
            .ok_or_else(|| anyhow::anyhow!("offer fixture"))?
            .remove("selection");
        assert!(serde_json::from_value::<WebsiteLoginSaveOffer>(wire).is_err());
        Ok(())
    }
}
