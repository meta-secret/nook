//! Thin WASM exports for portable auth-companion heuristics and host policy.

use crate::{NookAuthenticationPageObservation, NookAuthenticationPageObservations, TypedOutput};
use nook_companion_core::{
    AuthenticationAdvanceControlObservation, AuthenticationFormObservationPriority,
    BrowserOAuthLocation, BrowserOAuthLocationEvidence,
};
use nook_companion_core::{
    BackupCodeCandidates, SentinelVaultMatch, SimpleVaultBaseUrl, VaultAppBaseSelection,
};
use nook_companion_core::{
    OneTimeCodeEntryEvidence, OneTimeCodeEntrySignals, PageSecondFactorRoute,
};
use nook_core::AuthenticationControlText;
use nook_core::AuthenticationPageObservation;
use nook_core::BackupCodePageText;
use nook_core::VaultHostObservation;
use nook_core::VaultHostPolicy;
use nook_core::{OAuthOriginSupport, OAuthOriginUnsupportedReason, PageInputType};
use tsify::Ts;
use wasm_bindgen::prelude::wasm_bindgen;
use zeroize::Zeroizing;

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn page_has_backup_code_hint(text: &str) -> bool {
    BackupCodePageText::from(text).page_has_backup_code_hint()
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn extract_backup_code_candidates(
    text: String,
) -> Result<Ts<BackupCodeCandidates>, crate::NookRejection> {
    let text = Zeroizing::new(text);
    Ok(BackupCodePageText::from(text.as_str())
        .extract_backup_code_candidates()
        .encode()?)
}

#[wasm_bindgen]
#[derive(Clone, Debug)]
pub struct NookPageInputFieldObservation {
    inner: nook_core::PageInputFieldObservation,
}

/// Mirrors the `nook-companion-wasm` constructor; producers and consumers ship atomically and
/// mixed-version calls are unsupported (no defaults or compatibility branch).
#[wasm_bindgen]
impl NookPageInputFieldObservation {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::too_many_arguments, clippy::needless_pass_by_value)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: converts the DOM maxLength (-1 when absent) into PageInputMaxLength"
        )
    )]
    pub fn new(
        input_type: nook_core::PageInputType,
        disabled: bool,
        read_only: bool,
        autocomplete_tokens: Vec<String>,
        identity_text: String,
        login_context: bool,
        second_factor_route: PageSecondFactorRoute,
        input_mode: String,
        max_length: i32,
        pattern: String,
    ) -> Self {
        Self {
            inner: nook_core::PageInputFieldObservation {
                input_type,
                disabled,
                read_only,
                autocomplete_tokens,
                identity_text,
                login_context: login_context.into(),
                one_time_code_entry: OneTimeCodeEntryEvidence::Observed(OneTimeCodeEntrySignals {
                    second_factor_route,
                    input_mode: input_mode.as_str().into(),
                    max_length: max_length.into(),
                    pattern: pattern.as_str().into(),
                }),
            },
        }
    }
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn expand_identity_text(value: &str) -> String {
    AuthenticationControlText::from(value).expand_identity_text()
}

#[wasm_bindgen]
#[derive(Clone, Debug)]
pub struct NookLoginContextObservation {
    inner: nook_core::LoginContextObservation,
}

#[wasm_bindgen]
impl NookLoginContextObservation {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::needless_pass_by_value)]
    pub fn new(
        form_identity: String,
        ancestor_identities: Vec<String>,
        advance_control_label: String,
        path_context: String,
    ) -> Self {
        Self {
            inner: nook_core::LoginContextObservation {
                form_identity,
                ancestor_identities,
                advance_control_label,
                path_context,
            },
        }
    }
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn has_login_context(observation: &NookLoginContextObservation) -> bool {
    observation.inner.has_login_context()
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn looks_like_username_field(field: &NookPageInputFieldObservation) -> bool {
    field.inner.looks_like_username_field()
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn looks_like_one_time_code_field(field: &NookPageInputFieldObservation) -> bool {
    field.inner.looks_like_one_time_code_field()
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn looks_like_passkey_control_label(label: &str) -> bool {
    AuthenticationAdvanceControlObservation::looks_like_passkey_control_label(label)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn looks_like_manual_checkpoint_label(label: &str) -> bool {
    AuthenticationAdvanceControlObservation::looks_like_manual_checkpoint_label(label)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn looks_like_email_verification_body(body: &str) -> bool {
    AuthenticationAdvanceControlObservation::looks_like_email_verification_body(body)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn looks_like_login_advance_control_label(label: &str) -> bool {
    AuthenticationAdvanceControlObservation::looks_like_login_advance_control_label(label)
}

#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        raw_numeric_public_api,
        reason = "FFI boundary: projects the authentication-form ranking as a JavaScript Number scalar"
    )
)]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn authentication_form_observation_priority(
    observation: &NookAuthenticationPageObservation,
) -> u8 {
    AuthenticationFormObservationPriority::from(AuthenticationPageObservation::from(observation))
        .into()
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn authentication_page_observations_are_valid(
    observations: &NookAuthenticationPageObservations,
) -> bool {
    AuthenticationPageObservation::authentication_page_observations_are_valid(
        observations.into(),
    )
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn parse_page_input_type(value: &str) -> nook_core::PageInputType {
    PageInputType::parse(value)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn is_cloudflare_pr_preview_host(hostname: &str) -> bool {
    OAuthOriginUnsupportedReason::for_unregistered_hostname(hostname)
        == OAuthOriginUnsupportedReason::CloudflarePrPreview
}

#[wasm_bindgen]
#[derive(Clone, Debug)]
pub struct NookOAuthOriginSupport {
    inner: OAuthOriginSupport,
}

#[wasm_bindgen]
impl NookOAuthOriginSupport {
    #[wasm_bindgen]
    #[must_use]
    pub fn is_supported(&self) -> bool {
        matches!(
            self.inner,
            OAuthOriginSupport::LocationUnavailable | OAuthOriginSupport::Supported { .. }
        )
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn origin(&self) -> String {
        match &self.inner {
            OAuthOriginSupport::LocationUnavailable => String::new(),
            OAuthOriginSupport::Supported { origin }
            | OAuthOriginSupport::Unsupported { origin, .. } => origin.clone(),
        }
    }

    #[wasm_bindgen]
    #[must_use]
    pub fn is_unsupported(&self) -> bool {
        matches!(self.inner, OAuthOriginSupport::Unsupported { .. })
    }

    /// Reason when [`Self::is_unsupported`] is true; otherwise `UnregisteredOrigin`.
    #[wasm_bindgen]
    #[must_use]
    pub fn unsupported_reason(&self) -> OAuthOriginUnsupportedReason {
        match self.inner {
            OAuthOriginSupport::Unsupported { reason, .. } => reason,
            _ => OAuthOriginUnsupportedReason::UnregisteredOrigin,
        }
    }
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn resolve_oauth_origin_support(
    provider: nook_core::BrowserOAuthProvider,
    origin: &str,
    hostname: &str,
) -> NookOAuthOriginSupport {
    let location = if origin.is_empty() || hostname.is_empty() {
        BrowserOAuthLocation::Unavailable
    } else {
        BrowserOAuthLocation::Observed(BrowserOAuthLocationEvidence { origin, hostname })
    };
    NookOAuthOriginSupport {
        inner: provider.origin_support(location),
    }
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn default_simple_vault_url() -> String {
    nook_core::DEFAULT_SIMPLE_VAULT_URL.to_owned()
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn normalize_simple_vault_base_url(
    value: &str,
) -> Result<Ts<SimpleVaultBaseUrl>, crate::NookRejection> {
    Ok(SimpleVaultBaseUrl::try_from(value)?.encode()?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn simple_vault_url(base_url: &str, path: &str) -> Result<String, crate::NookRejection> {
    Ok(VaultHostPolicy::from(base_url).simple_vault_url(path)?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn simple_vault_match_pattern(base_url: &str) -> Result<String, crate::NookRejection> {
    Ok(VaultHostPolicy::from(base_url).simple_vault_match_pattern()?)
}

/// Matching Sentinel base URL for `base_url`, or an empty string when none matches.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn matching_sentinel_vault_base_url(base_url: &str) -> Result<String, crate::NookRejection> {
    Ok(
        match VaultHostPolicy::from(base_url).matching_sentinel_vault_base_url()? {
            SentinelVaultMatch::UnsupportedHost => String::new(),
            SentinelVaultMatch::MatchingBaseUrl(url) => url,
        },
    )
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn sentinel_vault_match_patterns(base_url: &str) -> Result<Vec<String>, crate::NookRejection> {
    Ok(VaultHostPolicy::from(base_url).sentinel_vault_match_patterns()?)
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn is_simple_vault_hostname(hostname: &str) -> bool {
    VaultHostObservation::from(hostname).is_simple_vault_hostname()
}

/// Deployment metadata file of the extension package a Simple vault page
/// served on `hostname` (`location.hostname`) offers.
#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn simple_vault_host_extension_metadata_file_name(hostname: &str) -> String {
    nook_companion_core::ExtensionMetadataFileName::from(nook_companion_core::SimpleVaultHost::from(VaultHostObservation::from(hostname)))
        .to_string()
}

/// Origin that hosts the extension package a Simple vault page served on
/// `hostname` (`location.hostname`) offers.
#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn simple_vault_host_extension_package_host(hostname: &str) -> nook_companion_core::ExtensionPackageHost {
    nook_companion_core::SimpleVaultHost::from(VaultHostObservation::from(hostname)).into()
}

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn is_sentinel_vault_hostname(hostname: &str) -> bool {
    VaultHostObservation::from(hostname).is_sentinel_vault_hostname()
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn nook_vault_app_exclude_match_patterns(
    base_url: &str,
) -> Result<Vec<String>, crate::NookRejection> {
    Ok(VaultHostPolicy::from(base_url).nook_vault_app_exclude_match_patterns()?)
}

/// `base_url` may be empty when no configured vault base is available.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn is_nook_vault_app_url(
    candidate_url: &str,
    base_url: &str,
) -> Result<bool, crate::NookRejection> {
    let base_url = if base_url.is_empty() {
        VaultAppBaseSelection::KnownNookHosts
    } else {
        VaultAppBaseSelection::Configured(base_url)
    };
    Ok(VaultHostObservation::from(candidate_url).is_nook_vault_app_url(base_url)?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn belongs_to_simple_vault(
    base_url: &str,
    candidate_url: &str,
) -> Result<bool, crate::NookRejection> {
    Ok(VaultHostPolicy::from(base_url).belongs_to_simple_vault(candidate_url)?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn belongs_to_sentinel_vault(
    base_url: &str,
    candidate_url: &str,
) -> Result<bool, crate::NookRejection> {
    Ok(VaultHostPolicy::from(base_url).belongs_to_sentinel_vault(candidate_url)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::BrowserOAuthProvider;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn oauth_origin_wasm_projection_preserves_missing_and_rejected_locations() {
        for (origin, hostname) in [("", "simple.nokey.sh"), ("https://simple.nokey.sh", "")] {
            let report =
                resolve_oauth_origin_support(BrowserOAuthProvider::GoogleDrive, origin, hostname);
            assert!(report.is_supported());
            assert!(!report.is_unsupported());
            assert_eq!(report.origin(), String::new());
            assert_eq!(
                report.unsupported_reason(),
                OAuthOriginUnsupportedReason::UnregisteredOrigin
            );
        }
        let origin = "https://pr-7.nokey-simple.pages.dev";
        let report = resolve_oauth_origin_support(
            BrowserOAuthProvider::ICloud,
            origin,
            "PR-7.NOKEY-SIMPLE.PAGES.DEV",
        );
        assert!(!report.is_supported());
        assert!(report.is_unsupported());
        assert_eq!(report.origin(), origin);
        assert_eq!(
            report.unsupported_reason(),
            OAuthOriginUnsupportedReason::CloudflarePrPreview
        );
        assert!(is_cloudflare_pr_preview_host("PR-7.NOKEY-SIMPLE.PAGES.DEV"));
        assert!(!is_cloudflare_pr_preview_host(
            "pr-7.nokey-simple.pages.dev.evil.test"
        ));
    }

    #[wasm_bindgen_test]
    fn simple_vault_host_offers_the_extension_package_of_that_host() {
        for (hostname, metadata) in [
            ("simple.meta-secret.io", "extension-meta-secret.json"),
            ("Simple.Meta-Secret.IO.", "extension-meta-secret.json"),
            ("simple.nokey.sh", "extension.json"),
            ("pr-7.nokey-simple.pages.dev", "extension.json"),
            ("simple.meta-secret.io.example.com", "extension.json"),
        ] {
            assert_eq!(
                simple_vault_host_extension_metadata_file_name(hostname),
                metadata,
                "{hostname}"
            );
        }
        for (hostname, package_host) in [
            (
                "simple.meta-secret.io",
                nook_companion_core::ExtensionPackageHost::SimpleVault,
            ),
            (
                "Simple.Meta-Secret.IO.",
                nook_companion_core::ExtensionPackageHost::SimpleVault,
            ),
            (
                "simple.nokey.sh",
                nook_companion_core::ExtensionPackageHost::Site,
            ),
            (
                "pr-7.nokey-simple.pages.dev",
                nook_companion_core::ExtensionPackageHost::Site,
            ),
            (
                "simple.meta-secret.io.example.com",
                nook_companion_core::ExtensionPackageHost::Site,
            ),
        ] {
            assert_eq!(
                simple_vault_host_extension_package_host(hostname),
                package_host,
                "{hostname}"
            );
        }
    }

    #[wasm_bindgen_test]
    fn oauth_origin_and_vault_host_wasm_exports_match_core_policy() {
        let supported = resolve_oauth_origin_support(
            BrowserOAuthProvider::GoogleDrive,
            "https://simple.nokey.sh",
            "simple.nokey.sh",
        );
        assert!(supported.is_supported());
        assert!(!supported.is_unsupported());

        assert!(VaultHostObservation::from("simple.dev.nokey.sh").is_simple_vault_hostname());
        assert!(VaultHostObservation::from("sentinel.nokey.sh").is_sentinel_vault_hostname());
        match normalize_simple_vault_base_url("https://simple.nokey.sh") {
            Ok(normalized) => assert_eq!(normalized.js_value(), "https://simple.nokey.sh/"),
            Err(error) => panic!("normalize failed: {error:?}"),
        }
    }

    #[wasm_bindgen_test]
    fn page_form_wasm_exports_match_core_policy() {
        let otp = NookPageInputFieldObservation::new(
            PageInputType::Text,
            false,
            false,
            Vec::new(),
            "Enter OTP Code".to_owned(),
            false,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );
        assert!(looks_like_one_time_code_field(&otp));

        let username = NookPageInputFieldObservation::new(
            PageInputType::Text,
            false,
            false,
            Vec::new(),
            "loginfmt".to_owned(),
            false,
            PageSecondFactorRoute::Unrelated,
            String::new(),
            -1,
            String::new(),
        );
        assert!(looks_like_username_field(&username));
        assert!(looks_like_login_advance_control_label("signin"));

        let login =
            NookAuthenticationPageObservation::new(1, 1, 0, 0, 0, false, false, false, false, 0);
        assert_eq!(authentication_form_observation_priority(&login), 4);
        let mut observations = NookAuthenticationPageObservations::new();
        observations.add(&login);
        assert!(authentication_page_observations_are_valid(&observations));
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn companion_heuristic_exports_cover_policy_and_url_paths_in_wasm()
    -> Result<(), crate::NookRejection> {
        let page = "Save your backup codes\nA1B2-C3D4-E5F6\n1234 5678\nThis sentence should not become a code.";
        assert!(page_has_backup_code_hint(page));
        assert!(!page_has_backup_code_hint("nothing useful"));
        let codes = extract_backup_code_candidates(page.to_owned())?;
        let decoded: Zeroizing<Vec<String>> = serde_wasm_bindgen::from_value(codes.js_value())?;
        assert!(
            decoded.as_slice().eq(&["A1B2-C3D4-E5F6", "1234 5678"]),
            "WASM returned different backup codes or changed their order"
        );
        assert_eq!(expand_identity_text("  Login  "), "login");

        assert_eq!(parse_page_input_type("email"), PageInputType::Email);
        assert_eq!(parse_page_input_type("unknown"), PageInputType::Other);
        let context = NookLoginContextObservation::new(
            "login-form".into(),
            vec!["account".into()],
            "Continue".into(),
            "/login".into(),
        );
        assert!(has_login_context(&context));
        assert!(looks_like_passkey_control_label("Use a passkey"));
        assert!(!looks_like_passkey_control_label("Continue"));
        assert!(looks_like_manual_checkpoint_label("I agree to the Terms"));
        assert!(looks_like_email_verification_body(
            "Please verify your email to continue"
        ));
        let base = "https://simple.nokey.sh/";
        assert_eq!(
            default_simple_vault_url(),
            nook_core::DEFAULT_SIMPLE_VAULT_URL
        );
        let normalized = normalize_simple_vault_base_url(base)?;
        assert_eq!(normalized.js_value(), base);
        let events = simple_vault_url(base, "events.json")?;
        assert_eq!(events, "https://simple.nokey.sh/events.json");
        assert_eq!(
            simple_vault_match_pattern(base)?,
            "https://simple.nokey.sh/*"
        );
        assert_eq!(
            matching_sentinel_vault_base_url(base)?,
            "https://sentinel.nokey.sh/"
        );
        assert_eq!(
            sentinel_vault_match_patterns(base)?,
            ["https://sentinel.nokey.sh/*"]
        );
        assert!(!nook_vault_app_exclude_match_patterns(base)?.is_empty());
        assert!(is_nook_vault_app_url(base, base)?);
        assert!(belongs_to_simple_vault(base, &events)?);
        assert!(!belongs_to_sentinel_vault(base, &events)?);
        Ok(())
    }
}
