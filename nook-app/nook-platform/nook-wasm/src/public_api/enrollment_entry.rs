#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use crate::NookDecryptedEnrollmentPayload;
use crate::NookError;
use crate::TypedOutput;
use nook_core::{CheckedEnrollmentEnvelope, EnrollmentEntryLabel, EnrollmentLinkInput};
use wasm_bindgen::prelude::wasm_bindgen;

/// Present the core eligibility decision. Sending still checks the actual
/// credential against Drive before recording a keyring invitation.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn classify_drive_invite_recipient(
    signed_in: &str,
    candidate: &str,
) -> Result<tsify::Ts<nook_core::DriveInviteRecipient>, crate::NookRejection> {
    Ok(nook_core::DriveInvite::classify_recipient(signed_in, candidate).encode()?)
}

/// Only a current, account-bound invitation carries a code across the boundary.
#[derive(serde::Serialize, serde::Deserialize, tsify::Tsify, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum NookDriveInviteDiscovery {
    Absent,
    Found { code: String },
}

/// One explicit provider connection, bounded to the newest private handoff.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn discover_drive_invite(
    access_token: String,
) -> Result<tsify::Ts<NookDriveInviteDiscovery>, crate::NookRejection> {
    use crate::storage::drive::{DriveStorageClient, invite::InviteSlot};
    let credential = DriveStorageClient::access_token(&zeroize::Zeroizing::new(access_token))?;
    let drive = DriveStorageClient::new(&credential);
    let InviteSlot::Occupied(file) = drive.invite_slot().await? else {
        return Ok(NookDriveInviteDiscovery::Absent.encode()?);
    };
    let account = drive.invite_account().await?;
    let code = file.read(&drive).await?;
    let now = nook_core::IsoTimestamp::parse(&crate::BrowserTimestamp::now().into_iso_string())?;
    let discovery = match nook_core::DriveInvite::open(&code, &account, &now)? {
        Some(code) => NookDriveInviteDiscovery::Found { code },
        None => NookDriveInviteDiscovery::Absent,
    };
    Ok(discovery.encode()?)
}

/// Cleanup is separate from join confirmation. A newer handoff stays intact.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn remove_drive_invite(
    access_token: String,
    code: String,
) -> Result<(), crate::NookRejection> {
    use crate::storage::drive::{DriveStorageClient, invite::InviteSlot};
    let credential = DriveStorageClient::access_token(&zeroize::Zeroizing::new(access_token))?;
    let drive = DriveStorageClient::new(&credential);
    if let InviteSlot::Occupied(file) = drive.invite_slot().await? {
        file.trash_matching(&drive, &code).await?;
    }
    Ok(())
}

/// Generate a suggested passphrase for one new device invitation.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn generate_invite_passphrase() -> Result<String, crate::NookRejection> {
    Ok(nook_core::EnrollmentInvite::generate_passphrase()?)
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookEnrollmentEntryLabelState {
    Unlabeled,
    Labeled,
}

#[wasm_bindgen]
pub struct NookEnrollmentEntryLabel(nook_core::EnrollmentEntryLabel);

#[wasm_bindgen]
impl NookEnrollmentEntryLabel {
    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn state(&self) -> NookEnrollmentEntryLabelState {
        match &self.0 {
            EnrollmentEntryLabel::Unlabeled => NookEnrollmentEntryLabelState::Unlabeled,
            EnrollmentEntryLabel::Labeled(_) => NookEnrollmentEntryLabelState::Labeled,
        }
    }

    #[wasm_bindgen(getter)]
    pub fn value(&self) -> Result<String, crate::NookRejection> {
        match &self.0 {
            EnrollmentEntryLabel::Unlabeled => {
                Err(NookError::invariant("enrollment entry does not have a label").into())
            }
            EnrollmentEntryLabel::Labeled(label) => Ok(label.clone()),
        }
    }
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn peek_enrollment_entry_id(code: &str) -> Result<String, crate::NookRejection> {
    let code = EnrollmentLinkInput { input: code }.normalize();
    Ok(CheckedEnrollmentEnvelope::parse(&code)
        .map(|checked| checked.envelope().entry_id.clone())?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn peek_enrollment_entry_label(
    code: &str,
) -> Result<NookEnrollmentEntryLabel, crate::NookRejection> {
    let code = EnrollmentLinkInput { input: code }.normalize();
    Ok(NookEnrollmentEntryLabel(
        CheckedEnrollmentEnvelope::parse(&code)
            .map(|checked| checked.envelope().entry_label.clone())?,
    ))
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn peek_enrollment_issued_at(code: &str) -> Result<String, crate::NookRejection> {
    let code = EnrollmentLinkInput { input: code }.normalize();
    Ok(CheckedEnrollmentEnvelope::parse(&code)
        .map(|checked| checked.envelope().issued_at.clone())?)
}

/// Apply word separators only to invitations discovered on private Drive.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decrypt_drive_enrollment_payload(
    code: &str,
    password: String,
) -> Result<NookDecryptedEnrollmentPayload, crate::NookRejection> {
    let phrase = nook_core::DriveInvitePassphrase::from_input(password);
    Ok(NookDecryptedEnrollmentPayload::from_core(
        phrase.decrypt(code)?,
    ))
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn decrypt_enrollment_payload(
    code: &str,
    password: &str,
) -> Result<NookDecryptedEnrollmentPayload, crate::NookRejection> {
    let code = EnrollmentLinkInput { input: code }.normalize();
    Ok(NookDecryptedEnrollmentPayload::from_core(
        CheckedEnrollmentEnvelope::parse(&code)?.decrypt(password)?,
    ))
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn build_enrollment_link(code: &str, base_url: &str) -> String {
    EnrollmentLinkInput { input: code }.link(base_url)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn build_sentinel_genesis_request_link(
    request_json: &str,
    base_url: &str,
) -> Result<String, crate::NookRejection> {
    Ok((nook_core::SentinelGenesisLinkInput {
        input: request_json,
    })
    .request_link(base_url)?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn normalize_sentinel_genesis_request(input: &str) -> Result<String, crate::NookRejection> {
    Ok((nook_core::SentinelGenesisLinkInput { input }).canonical_request()?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn build_sentinel_genesis_participant_response_link(
    response_json: &str,
    base_url: &str,
) -> Result<String, crate::NookRejection> {
    Ok((nook_core::SentinelGenesisLinkInput {
        input: response_json,
    })
    .response_link(base_url)?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn normalize_sentinel_genesis_participant_payload(
    input: &str,
) -> Result<String, crate::NookRejection> {
    Ok((nook_core::SentinelGenesisLinkInput { input }).canonical_response()?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn sentinel_genesis_participant_fingerprint(
    input: &str,
) -> Result<String, crate::NookRejection> {
    Ok((nook_core::SentinelGenesisLinkInput { input }).reported_fingerprint()?)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn normalize_enrollment_code(code: &str) -> String {
    EnrollmentLinkInput { input: code }.normalize()
}

#[cfg(test)]
#[allow(unused_imports)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    fn only_found_discovery_carries_ciphertext() -> Result<(), crate::NookRejection> {
        use crate::TypedInput;
        for discovery in [
            NookDriveInviteDiscovery::Absent,
            NookDriveInviteDiscovery::Found {
                code: "sealed-fixture".to_owned(),
            },
        ] {
            let encoded = discovery.encode()?;
            assert!(encoded.decode()? == discovery);
        }
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    fn recipient_states_cross_the_typed_boundary() -> Result<(), crate::NookRejection> {
        use crate::TypedInput;
        use nook_core::DriveInviteRecipient;
        for (candidate, expected) in [
            ("Owner@example.test", DriveInviteRecipient::Same),
            ("other@example.test", DriveInviteRecipient::Other),
            ("", DriveInviteRecipient::Unavailable),
        ] {
            let state = classify_drive_invite_recipient("owner@example.test", candidate)?;
            assert_eq!(state.decode()?, expected);
        }
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    fn generated_invite_passphrase_is_four_hyphen_separated_words()
    -> Result<(), crate::NookRejection> {
        let phrase = generate_invite_passphrase()?;
        assert_eq!(phrase.split('-').count(), 4);
        assert!(
            phrase
                .split('-')
                .all(|word| !word.is_empty()
                    && word.bytes().all(|letter| letter.is_ascii_lowercase()))
        );
        Ok(())
    }

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    fn enrollment_labels_links_and_normalization_project_typed_values() {
        let unlabeled = NookEnrollmentEntryLabel(EnrollmentEntryLabel::Unlabeled);
        assert_eq!(unlabeled.state(), NookEnrollmentEntryLabelState::Unlabeled);
        assert!(unlabeled.value().is_err());
        let labeled = NookEnrollmentEntryLabel(EnrollmentEntryLabel::Labeled("Work".into()));
        assert_eq!(labeled.state(), NookEnrollmentEntryLabelState::Labeled);
        assert_eq!(labeled.value().unwrap(), "Work");

        assert_eq!(normalize_enrollment_code(" ab-cd \n"), "ab-cd");
        assert_eq!(
            build_enrollment_link("CODE", "https://example.test/"),
            "https://example.test/#enroll=CODE"
        );
        assert!(peek_enrollment_entry_id("not-a-code").is_err());
        assert!(
            decrypt_drive_enrollment_payload("not-a-code", "one two three four five".to_owned())
                .is_err()
        );
        assert!(peek_enrollment_entry_label("not-a-code").is_err());
        assert!(peek_enrollment_issued_at("not-a-code").is_err());
        assert!(build_sentinel_genesis_request_link("{}", "https://example.test").is_err());
        assert!(normalize_sentinel_genesis_request("{}\n").is_err());
        assert!(
            build_sentinel_genesis_participant_response_link("{}", "https://example.test").is_err()
        );
        assert!(normalize_sentinel_genesis_participant_payload("{}\n").is_err());
        assert!(sentinel_genesis_participant_fingerprint("{}").is_err());
    }
}
