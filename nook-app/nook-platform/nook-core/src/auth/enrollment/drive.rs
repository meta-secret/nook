//! Private Drive discovery reuses the enrollment wire format. Discovery
//! metadata is untrusted. Only the decrypted grant and the signed keyring
//! log authorize a join, including expiry and one-time use.
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::{
    AuthorizedAccountEmail, CheckedEnrollmentEnvelope, DecryptedEnrollmentPayload,
    EnrollmentEntryLabel, EnrollmentError, EnrollmentIssuance, EnrollmentIssueInput,
    EnrollmentProviderDataRef, EnrollmentProviders, EnrollmentRandomError, IsoTimestamp,
    SharedEnrollmentProviderData,
};
use nook_auth2::{
    DriveEnrollmentHint, EnrollmentCodeError, EnrollmentResult, RecoveryWord, SharedGrantError,
};
use serde::{Deserialize, Serialize};
use time::error::Parse;
use time::format_description::well_known::Rfc3339;
use time::{Duration, OffsetDateTime};
use tsify::Tsify;
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
pub enum DriveInviteError {
    #[error("{0}")]
    Enrollment(#[from] EnrollmentError),
    #[error("Invalid enrollment code.")]
    Time(#[from] Parse),
}

/// Only a recipient-checked grant with its own discovery hint can be sealed.
pub struct DriveInvite {
    input: EnrollmentIssueInput,
    hint: DriveEnrollmentHint,
}

/// Relationship to the signed-in account. A different account still
/// requires explicit selection and a writable grant from Drive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub enum DriveInviteRecipient {
    Same,
    Other,
    Unavailable,
}

/// Only expose the words for encryption, decryption and immediate display.
/// Drop wipes them, including when an upload fails or is cancelled.
pub struct DriveInvitePassphrase(Zeroizing<String>);

impl DriveInvitePassphrase {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    // Five independent uniform draws from 17,576 words give about 70.5 bits.
    fn generate() -> EnrollmentResult<Self> {
        let mut words = [""; 5];
        for word in &mut words {
            *word = RecoveryWord::generate()
                .map_err(EnrollmentRandomError::DriveInvite)?
                .text();
        }
        Ok(Self(Zeroizing::new(words.join("-"))))
    }
}

impl From<String> for DriveInvitePassphrase {
    /// Canonicalize separators once. Older ten-word invitations use the same
    /// hyphenated input to the KDF, so no version detection or retry is needed.
    fn from(input: String) -> Self {
        let input = Zeroizing::new(input);
        let mut canonical = Zeroizing::new(String::with_capacity(input.len()));
        let mut words = input
            .split(|ch: char| ch == '-' || ch.is_whitespace())
            .filter(|word| !word.is_empty());
        if let Some(first) = words.next() {
            canonical.push_str(first);
            for word in words {
                canonical.push('-');
                canonical.push_str(word);
            }
        }
        Self(canonical)
    }
}

impl DriveInvitePassphrase {
    /// Both the provider preview and the final join consume the same kind
    /// of passphrase and require a credential-free Drive grant.
    pub fn decrypt(self, code: &str) -> EnrollmentResult<DecryptedEnrollmentPayload> {
        let payload = CheckedEnrollmentEnvelope::parse_current(code)?.decrypt(self.as_str())?;
        DriveInvite::check_grant(&payload.providers)?;
        Ok(payload)
    }
}

impl DriveInvite {
    /// Neither a missing identity nor an invalid address may offer sharing.
    #[must_use]
    pub fn classify_recipient(signed_in: &str, candidate: &str) -> DriveInviteRecipient {
        let (Ok(account), Ok(recipient)) = (
            AuthorizedAccountEmail::try_from(signed_in),
            AuthorizedAccountEmail::try_from(candidate),
        ) else {
            return DriveInviteRecipient::Unavailable;
        };
        if account.same_account(&recipient) {
            DriveInviteRecipient::Same
        } else {
            DriveInviteRecipient::Other
        }
    }

    /// Called before publishing the signed invitation and again before sealing it.
    /// Additional mounts could carry credentials intended for a different channel.
    pub fn check_recipient(
        providers: &EnrollmentProviders,
        account: &AuthorizedAccountEmail,
    ) -> EnrollmentResult<()> {
        if !account.same_account(&Self::recipient(providers)?) {
            return Err(EnrollmentError::MalformedSharedProviderGrant(
                SharedGrantError::Invalid,
            ));
        }
        Ok(())
    }

    /// Check the decrypted scope before the joiner's Drive sign-in is verified.
    pub fn check_grant(providers: &EnrollmentProviders) -> EnrollmentResult<()> {
        Self::recipient(providers).map(|_| ())
    }

    fn recipient(providers: &EnrollmentProviders) -> EnrollmentResult<AuthorizedAccountEmail> {
        match EnrollmentProviderDataRef::from(providers.first()) {
            EnrollmentProviderDataRef::Shared(SharedEnrollmentProviderData::GoogleDrive {
                joiner_identity,
                storage_target_id,
                ..
            }) if providers.iter().nth(1).is_none() && !storage_target_id.trim().is_empty() => {
                AuthorizedAccountEmail::try_from(joiner_identity.as_str())
                    .map_err(SharedGrantError::Account)
                    .map_err(EnrollmentError::MalformedSharedProviderGrant)
            }
            EnrollmentProviderDataRef::Personal(_) | EnrollmentProviderDataRef::Shared(_) => Err(
                EnrollmentError::MalformedSharedProviderGrant(SharedGrantError::Invalid),
            ),
        }
    }

    /// Return the ciphertext for Drive and a separate, display-only passphrase.
    /// Replace caller-provided metadata so no label or account appears in clear.
    pub fn issue(
        input: EnrollmentIssueInput,
        account: &AuthorizedAccountEmail,
        now: &IsoTimestamp,
    ) -> Result<(String, DriveInvitePassphrase), DriveInviteError> {
        Self::check_recipient(&input.providers, account)?;
        Self::instant(now.as_str())?;
        Self {
            input,
            hint: account.drive_hint(now),
        }
        .seal()
        .map_err(DriveInviteError::from)
    }

    fn seal(self) -> EnrollmentResult<(String, DriveInvitePassphrase)> {
        let Self { input, hint } = self;
        let password = DriveInvitePassphrase::generate()?;
        let code = EnrollmentIssuance {
            input: &input,
            password: password.as_str(),
            entry_label: "",
        }
        .check_drive(hint)?
        .issue()?;
        Ok((code, password))
    }

    /// Only offer current, same-account codes. This performs no decryption.
    pub fn open(
        file: &str,
        account: &AuthorizedAccountEmail,
        now: &IsoTimestamp,
    ) -> Result<Option<String>, DriveInviteError> {
        let checked = CheckedEnrollmentEnvelope::parse_current(file)?;
        let envelope = checked.envelope();
        let age = Self::instant(now.as_str())? - Self::instant(&envelope.issued_at)?;
        if age.is_negative() || envelope.entry_label != EnrollmentEntryLabel::Unlabeled {
            return Err(EnrollmentError::InvalidCode(EnrollmentCodeError::Invalid).into());
        }
        account.check_drive_hint(envelope)?;
        Ok((age < Duration::hours(24)).then(|| file.trim().to_owned()))
    }

    fn instant(value: &str) -> Result<OffsetDateTime, Parse> {
        OffsetDateTime::parse(value, &Rfc3339)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        EnrollmentInvite, EnrollmentKeyringTarget, EnrollmentProvider, InviteSigningSeed,
        KeyringId, KeyringInviteId, PersonalEnrollmentProvider, SharedEnrollmentProvider,
    };

    #[test]
    fn malformed_invitation_time_retains_the_parser_without_disclosing_text() -> anyhow::Result<()>
    {
        use std::error::Error;
        let failure = DriveInvite::instant("private timestamp").map_err(DriveInviteError::from);
        let Err(error) = failure else {
            anyhow::bail!("invalid timestamp was accepted");
        };
        assert!(error.source().is_some_and(|source| source.is::<Parse>()));
        assert_eq!(error.to_string(), "Invalid enrollment code.");
        assert!(!format!("{error:?}").contains("private timestamp"));
        Ok(())
    }

    const OWNER: &str = "owner@example.com";
    const ISSUED: &str = "2026-10-31T12:00:00Z";

    impl DriveInvite {
        fn grant() -> EnrollmentProvider {
            EnrollmentProvider::from(SharedEnrollmentProvider::google_drive(
                OWNER.to_owned(),
                "private-folder".to_owned(),
            ))
        }

        fn input() -> anyhow::Result<EnrollmentIssueInput> {
            Ok(EnrollmentIssueInput {
                providers: EnrollmentProviders::from(Self::grant()),
                keyring: EnrollmentKeyringTarget {
                    keyring_id: KeyringId::generate()?,
                    label: "Private keyring".to_owned(),
                },
                invite: EnrollmentInvite {
                    invite_id: KeyringInviteId::parse("inv_abcdefghijk")?,
                    signing_seed: InviteSigningSeed::generate()?,
                    vaults: Vec::new(),
                },
                entry_id: OWNER.to_owned(),
                issued_at: "untrusted".to_owned(),
            })
        }
    }

    #[test]
    fn sharing_requires_two_known_distinct_accounts() {
        assert_eq!(
            DriveInvite::classify_recipient(OWNER, " Owner@EXAMPLE.com "),
            DriveInviteRecipient::Same
        );
        assert_eq!(
            DriveInvite::classify_recipient(OWNER, "another@example.com"),
            DriveInviteRecipient::Other
        );
        for invalid in ["", "   ", "missing-domain", "name@.com", "a b@example.com"] {
            for (signed_in, candidate) in [(OWNER, invalid), (invalid, OWNER), (invalid, invalid)] {
                assert_eq!(
                    DriveInvite::classify_recipient(signed_in, candidate),
                    DriveInviteRecipient::Unavailable
                );
            }
        }
    }

    #[test]
    fn only_the_signed_in_account_and_one_drive_grant_can_issue() -> anyhow::Result<()> {
        let owner = AuthorizedAccountEmail::try_from(OWNER)?;
        let other = AuthorizedAccountEmail::try_from("different@example.com")?;
        let drive = DriveInvite::grant();
        let local = EnrollmentProvider::from(PersonalEnrollmentProvider::local());
        let cloud = EnrollmentProvider::from(SharedEnrollmentProvider::icloud(
            OWNER.to_owned(),
            "share".to_owned(),
        ));
        let blank = EnrollmentProvider::from(SharedEnrollmentProvider::google_drive(
            OWNER.to_owned(),
            " ".to_owned(),
        ));
        let unnamed = EnrollmentProvider::from(SharedEnrollmentProvider::google_drive(
            String::new(),
            "folder".to_owned(),
        ));
        for providers in [
            EnrollmentProviders::new(drive, vec![local.clone()]),
            EnrollmentProviders::from(local),
            EnrollmentProviders::from(cloud),
            EnrollmentProviders::from(blank),
            EnrollmentProviders::from(unnamed),
        ] {
            assert!(DriveInvite::check_grant(&providers).is_err());
            assert!(DriveInvite::check_recipient(&providers, &owner).is_err());
        }
        let now = IsoTimestamp::parse(ISSUED)?;
        assert!(DriveInvite::issue(DriveInvite::input()?, &other, &now).is_err());
        Ok(())
    }

    #[test]
    fn discovery_keeps_the_passphrase_separate_and_expires_at_one_day() -> anyhow::Result<()> {
        let owner = AuthorizedAccountEmail::try_from(OWNER)?;
        let same = AuthorizedAccountEmail::try_from(" Owner@EXAMPLE.com ")?;
        let other = AuthorizedAccountEmail::try_from("different@example.com")?;
        let now = IsoTimestamp::parse(ISSUED)?;
        let (file, password) = DriveInvite::issue(DriveInvite::input()?, &same, &now)?;
        assert_eq!(password.as_str().split('-').count(), 5);
        assert!(!file.contains(password.as_str()));
        let last = IsoTimestamp::parse("2026-11-01T12:59:59.999+01:00")?;
        let Some(code) = DriveInvite::open(&file, &owner, &last)? else {
            anyhow::bail!("a current invitation must be discoverable");
        };
        let checked = CheckedEnrollmentEnvelope::parse(&code)?;
        assert_eq!(checked.envelope().issued_at, ISSUED);
        assert_ne!(checked.envelope().entry_id, OWNER);
        assert!(matches!(
            checked.envelope().entry_label,
            EnrollmentEntryLabel::Unlabeled
        ));
        // The exact copied code and hyphenated words also work in manual enrollment.
        let payload = checked.decrypt(password.as_str())?;
        DriveInvite::check_grant(&payload.providers)?;
        assert_eq!(payload.providers.first(), &DriveInvite::grant());
        assert_eq!(payload.keyring.label, "Private keyring");
        assert!(matches!(
            DriveInvitePassphrase::from("wrong".to_owned()).decrypt(&code),
            Err(EnrollmentError::WrongPassword(_))
        ));
        let expires = IsoTimestamp::parse("2026-11-01T12:00:00Z")?;
        assert!(DriveInvite::open(&file, &owner, &expires)?.is_none());
        assert!(DriveInvite::open(&file, &other, &now).is_err());
        assert!(DriveInvite::open("malformed", &owner, &now).is_err());
        for time in ["2026-10-31T11:59:59Z", "T-invalid"] {
            let clock = IsoTimestamp::parse(time)?;
            assert!(DriveInvite::open(&file, &owner, &clock).is_err());
        }
        Ok(())
    }

    #[test]
    fn copied_and_space_separated_words_open_the_same_drive_invite() -> anyhow::Result<()> {
        let input = DriveInvite::input()?;
        let now = IsoTimestamp::parse(ISSUED)?;
        let account = AuthorizedAccountEmail::try_from(OWNER)?;
        let copied = "one-two-three-four-five";
        let file = EnrollmentIssuance {
            input: &input,
            password: copied,
            entry_label: "",
        }
        .check_drive(account.drive_hint(&now))?
        .issue()?;
        let manual = CheckedEnrollmentEnvelope::parse(&file)?.decrypt(copied)?;
        for typed in [copied, "one two three four five"] {
            let phrase = DriveInvitePassphrase::from(typed.to_owned());
            assert!(phrase.decrypt(&file)?.eq(&manual));
        }
        Ok(())
    }

    #[test]
    fn earlier_ten_word_drive_codes_still_use_one_hyphenated_key() -> anyhow::Result<()> {
        let input = DriveInvite::input()?;
        let now = IsoTimestamp::parse(ISSUED)?;
        let account = AuthorizedAccountEmail::try_from(OWNER)?;
        let original = "one-two-three-four-five-six-seven-eight-nine-ten";
        let file = EnrollmentIssuance {
            input: &input,
            password: original,
            entry_label: "",
        }
        .check_drive(account.drive_hint(&now))?
        .issue()?;
        let Some(code) = DriveInvite::open(&file, &account, &now)? else {
            anyhow::bail!("older invitation was not discoverable");
        };
        // The general manual path continues to require the exact internal separators.
        assert!(matches!(
            CheckedEnrollmentEnvelope::parse(&code)?
                .decrypt("one two three four five six seven eight nine ten"),
            Err(EnrollmentError::WrongPassword(_))
        ));
        for typed in [
            original,
            "  one two-three   four five six seven eight nine ten  ",
        ] {
            let phrase = DriveInvitePassphrase::from(typed.to_owned());
            let payload = phrase.decrypt(&code)?;
            assert_eq!(payload.providers.first(), &DriveInvite::grant());
        }
        Ok(())
    }
}
