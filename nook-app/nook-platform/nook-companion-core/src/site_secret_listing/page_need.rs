#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

//! What the active tab's page currently needs from the "This site" listing.
//!
//! The content script classifies its page into an [`AuthenticationWorkflowMatch`]
//! as it does for the in-page widget; this module derives the listing filter
//! from that classification, so the workflow vocabulary has a single owner.

use super::{
    SiteSecretEmptyHint, SiteSecretKind, SiteSecretListingSummary, SiteSecretMessageKey,
    SiteSecretPageOffer,
};
use crate::{
    AuthenticationWorkflowAction, AuthenticationWorkflowKind, AuthenticationWorkflowMatch,
};
use nook_i18n::keys;
use wasm_bindgen::prelude::wasm_bindgen;

/// The secret kinds the page's recognized authentication form needs.
#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SitePageNeed {
    /// A second-factor code challenge: authenticators only.
    OneTimeCode,
    /// A login, sign-up, or password-change form: logins only.
    Credentials,
    /// No recognized authentication form: every site-bound kind.
    AnySiteSecret,
    /// The page shows an authenticator setup (its QR code or setup key):
    /// every site-bound kind, and the offer to add that authenticator.
    AuthenticatorSetup,
}

impl From<AuthenticationWorkflowKind> for SitePageNeed {
    fn from(kind: AuthenticationWorkflowKind) -> Self {
        match kind {
            AuthenticationWorkflowKind::TotpChallenge => Self::OneTimeCode,
            AuthenticationWorkflowKind::Login
            | AuthenticationWorkflowKind::Signup
            | AuthenticationWorkflowKind::PasswordChange => Self::Credentials,
            // Authenticator enrollment shows a setup secret, not a fillable
            // form; a manual page is one Nook could not classify.
            AuthenticationWorkflowKind::TotpEnrollment | AuthenticationWorkflowKind::Manual => {
                Self::AnySiteSecret
            }
        }
    }
}

impl From<AuthenticationWorkflowMatch> for SitePageNeed {
    fn from(workflow: AuthenticationWorkflowMatch) -> Self {
        match workflow {
            AuthenticationWorkflowMatch::NoMatch | AuthenticationWorkflowMatch::Rejected => {
                Self::AnySiteSecret
            }
            AuthenticationWorkflowMatch::Matched(snapshot) => match snapshot.action {
                // A setup page, or its verify step while the QR code or setup
                // key is still shown, holds an authenticator Nook can add.
                AuthenticationWorkflowAction::EnrollAuthenticator
                | AuthenticationWorkflowAction::FillTotp
                    if snapshot.kind == AuthenticationWorkflowKind::TotpEnrollment =>
                {
                    Self::AuthenticatorSetup
                }
                AuthenticationWorkflowAction::ContinueWithNook
                | AuthenticationWorkflowAction::GeneratePassword
                | AuthenticationWorkflowAction::FillTotp
                | AuthenticationWorkflowAction::EnrollAuthenticator
                | AuthenticationWorkflowAction::UsePasskey
                | AuthenticationWorkflowAction::CreatePasskey
                | AuthenticationWorkflowAction::TakeOver
                | AuthenticationWorkflowAction::SaveBackupCodes => Self::from(snapshot.kind),
            },
        }
    }
}

/// What the panel offers for the page itself, beside its sections.
impl From<SitePageNeed> for SiteSecretPageOffer {
    fn from(need: SitePageNeed) -> Self {
        match need {
            SitePageNeed::AuthenticatorSetup => Self::AddAuthenticator {
                label_key: SiteSecretMessageKey::from(
                    keys::ExtensionKey::ActionSiteAddAuthenticator,
                ),
            },
            SitePageNeed::OneTimeCode | SitePageNeed::Credentials | SitePageNeed::AnySiteSecret => {
                Self::Absent
            }
        }
    }
}

/// The listing summary when no section has a row this need admits.
impl From<SitePageNeed> for SiteSecretListingSummary {
    fn from(need: SitePageNeed) -> Self {
        let save_hint = SiteSecretEmptyHint::Shown {
            message_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionSiteEmptyHint),
        };
        match need {
            SitePageNeed::OneTimeCode => Self::Empty {
                message_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionSiteEmptyTotp),
                hint: SiteSecretEmptyHint::Absent,
            },
            SitePageNeed::Credentials => Self::Empty {
                message_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionSiteEmpty),
                hint: save_hint,
            },
            SitePageNeed::AnySiteSecret | SitePageNeed::AuthenticatorSetup => Self::Empty {
                message_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionSiteEmptyAny),
                hint: save_hint,
            },
        }
    }
}

/// Whether a kind serves the page's current need.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SiteSecretRelevance {
    Relevant,
    Hidden,
}

impl SiteSecretKind {
    /// Exhaustive page-need filter: a code challenge shows authenticators,
    /// a login or sign-up form shows logins, any other page every kind.
    pub(super) const fn relevance(self, need: SitePageNeed) -> SiteSecretRelevance {
        match need {
            SitePageNeed::OneTimeCode => match self {
                Self::Authenticator => SiteSecretRelevance::Relevant,
                Self::Login | Self::Passkey | Self::ApiKey => SiteSecretRelevance::Hidden,
            },
            SitePageNeed::Credentials => match self {
                Self::Login => SiteSecretRelevance::Relevant,
                Self::Authenticator | Self::Passkey | Self::ApiKey => SiteSecretRelevance::Hidden,
            },
            SitePageNeed::AnySiteSecret | SitePageNeed::AuthenticatorSetup => match self {
                Self::Login | Self::Authenticator | Self::Passkey | Self::ApiKey => {
                    SiteSecretRelevance::Relevant
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AuthenticationFieldCount, AuthenticationPageObservation};

    struct WorkflowCase {
        kind: AuthenticationWorkflowKind,
        need: SitePageNeed,
    }

    #[test]
    fn every_workflow_kind_selects_its_page_need() {
        for case in [
            WorkflowCase {
                kind: AuthenticationWorkflowKind::TotpChallenge,
                need: SitePageNeed::OneTimeCode,
            },
            WorkflowCase {
                kind: AuthenticationWorkflowKind::Login,
                need: SitePageNeed::Credentials,
            },
            WorkflowCase {
                kind: AuthenticationWorkflowKind::Signup,
                need: SitePageNeed::Credentials,
            },
            WorkflowCase {
                kind: AuthenticationWorkflowKind::PasswordChange,
                need: SitePageNeed::Credentials,
            },
            WorkflowCase {
                kind: AuthenticationWorkflowKind::TotpEnrollment,
                need: SitePageNeed::AnySiteSecret,
            },
            WorkflowCase {
                kind: AuthenticationWorkflowKind::Manual,
                need: SitePageNeed::AnySiteSecret,
            },
        ] {
            assert_eq!(SitePageNeed::from(case.kind), case.need, "{:?}", case.kind);
        }
    }

    #[test]
    fn unrecognized_workflow_matches_need_every_kind() {
        for workflow in [
            AuthenticationWorkflowMatch::NoMatch,
            AuthenticationWorkflowMatch::Rejected,
        ] {
            assert_eq!(SitePageNeed::from(workflow), SitePageNeed::AnySiteSecret);
        }
    }

    #[test]
    fn classified_pages_select_the_listing_filter() {
        let totp_page = AuthenticationPageObservation {
            one_time_code_field_count: AuthenticationFieldCount::from(1),
            ..AuthenticationPageObservation::default()
        };
        assert_eq!(
            SitePageNeed::from(AuthenticationWorkflowMatch::from(totp_page)),
            SitePageNeed::OneTimeCode
        );
        let login_page = AuthenticationPageObservation {
            username_field_count: AuthenticationFieldCount::from(1),
            current_password_field_count: AuthenticationFieldCount::from(1),
            ..AuthenticationPageObservation::default()
        };
        assert_eq!(
            SitePageNeed::from(AuthenticationWorkflowMatch::from(login_page)),
            SitePageNeed::Credentials
        );
        assert_eq!(
            SitePageNeed::from(AuthenticationWorkflowMatch::from(
                AuthenticationPageObservation::default()
            )),
            SitePageNeed::AnySiteSecret
        );
    }
}

#[cfg(test)]
mod authenticator_setup_tests {
    use super::*;
    use crate::{
        AuthenticationEnrollmentObservation, AuthenticationFieldCount,
        AuthenticationPageObservation,
    };

    fn add_authenticator_offer() -> SiteSecretPageOffer {
        SiteSecretPageOffer::AddAuthenticator {
            label_key: SiteSecretMessageKey::from(keys::ExtensionKey::ActionSiteAddAuthenticator),
        }
    }

    #[test]
    fn formless_setup_dialog_offers_to_add_the_authenticator() {
        let need = SitePageNeed::from(
            AuthenticationWorkflowMatch::authentication_enrollment_workflow_match(
                AuthenticationEnrollmentObservation {
                    authenticator_setup_hint: true.into(),
                    backup_codes_copy: "",
                    manual_checkpoint_present: false.into(),
                },
            ),
        );
        assert_eq!(need, SitePageNeed::AuthenticatorSetup);
        assert_eq!(SiteSecretPageOffer::from(need), add_authenticator_offer());
        // Replacing an authenticator keeps the saved one listed beside the offer.
        for kind in [
            SiteSecretKind::Login,
            SiteSecretKind::Authenticator,
            SiteSecretKind::Passkey,
            SiteSecretKind::ApiKey,
        ] {
            assert_eq!(kind.relevance(need), SiteSecretRelevance::Relevant);
        }
    }

    #[test]
    fn verify_step_that_still_shows_the_setup_offers_to_add_it() {
        let verify_beside_qr = AuthenticationPageObservation {
            one_time_code_field_count: AuthenticationFieldCount::from(1),
            authenticator_setup_hint: true,
            ..AuthenticationPageObservation::default()
        };
        let need = SitePageNeed::from(AuthenticationWorkflowMatch::from(verify_beside_qr));
        assert_eq!(need, SitePageNeed::AuthenticatorSetup);
        assert_eq!(SiteSecretPageOffer::from(need), add_authenticator_offer());
    }

    #[test]
    fn pages_without_a_setup_offer_nothing() {
        let backup_codes_only =
            AuthenticationWorkflowMatch::authentication_enrollment_workflow_match(
                AuthenticationEnrollmentObservation {
                    authenticator_setup_hint: false.into(),
                    backup_codes_copy: "Save your recovery codes",
                    manual_checkpoint_present: false.into(),
                },
            );
        let code_challenge = AuthenticationWorkflowMatch::from(AuthenticationPageObservation {
            one_time_code_field_count: AuthenticationFieldCount::from(1),
            ..AuthenticationPageObservation::default()
        });
        for workflow in [
            backup_codes_only,
            code_challenge,
            AuthenticationWorkflowMatch::NoMatch,
            AuthenticationWorkflowMatch::Rejected,
        ] {
            assert_eq!(
                SiteSecretPageOffer::from(SitePageNeed::from(workflow)),
                SiteSecretPageOffer::Absent,
                "{workflow:?}"
            );
        }
    }
}
