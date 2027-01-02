#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use crate::{
    ExtensionConnectScope, ExtensionPairingApprovalEpochMilliseconds, ExtensionPairingVaultType,
};
use nook_auth2::{Sha256Hex, StoreId};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use tsify::Tsify;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error, strum::EnumDiscriminants)]
#[strum_discriminants(name(CompanionPairingErrorKind))]
#[strum_discriminants(derive(serde::Serialize, serde::Deserialize, tsify::Tsify))]
#[strum_discriminants(serde(rename_all = "camelCase"))]
#[strum_discriminants(doc = "Why a companion pairing was refused.")]
pub enum CompanionPairingError {
    #[error("companion pairing value is empty or malformed")]
    InvalidValue,
    #[error("companion pairing request has expired")]
    RequestExpired,
    #[error("companion pairing response does not match the active request")]
    RequestMismatch,
    #[error("companion pairing authority is unavailable or already consumed")]
    AuthorityUnavailable,
    #[error("companion pairing installation does not match the issued request")]
    InstallationMismatch,
    #[error("companion pairing vault does not match the approved request")]
    VaultMismatch,
    #[error("companion pairing scopes do not match the issued request")]
    ScopeMismatch,
    #[error("companion pairing provider manifest does not match the approval")]
    ProviderManifestMismatch,
    #[error("companion pairing provider credentials do not match the installation recipient")]
    ProviderRecipientMismatch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "kebab-case")]
pub enum CompanionPairingFailure {
    InvalidValue,
    RequestExpired,
    RequestMismatch,
    AuthorityUnavailable,
    InstallationMismatch,
    VaultMismatch,
    ScopeMismatch,
    ProviderManifestMismatch,
    ProviderRecipientMismatch,
}

impl From<CompanionPairingError> for CompanionPairingFailure {
    fn from(error: CompanionPairingError) -> Self {
        match error {
            CompanionPairingError::InvalidValue => Self::InvalidValue,
            CompanionPairingError::RequestExpired => Self::RequestExpired,
            CompanionPairingError::RequestMismatch => Self::RequestMismatch,
            CompanionPairingError::AuthorityUnavailable => Self::AuthorityUnavailable,
            CompanionPairingError::InstallationMismatch => Self::InstallationMismatch,
            CompanionPairingError::VaultMismatch => Self::VaultMismatch,
            CompanionPairingError::ScopeMismatch => Self::ScopeMismatch,
            CompanionPairingError::ProviderManifestMismatch => Self::ProviderManifestMismatch,
            CompanionPairingError::ProviderRecipientMismatch => Self::ProviderRecipientMismatch,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Serialize, Tsify, Deserialize)]
#[serde(transparent)]
#[tsify(type = "number")]
pub struct CompanionPairingEpochMilliseconds(f64);

impl CompanionPairingEpochMilliseconds {
    fn validate(self) -> Result<(), CompanionPairingError> {
        let Self(millis) = self;
        match millis {
            1.0..=9_007_199_254_740_991.0 if millis.fract() == 0.0 => Ok(()),
            _ => Err(CompanionPairingError::InvalidValue),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(try_from = "String")]
#[tsify(type = "string")]
pub struct CompanionPairingProviderManifestDigest(Sha256Hex);

/// Only digest validation may create these input-free SHA-256 failures.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
#[error("companion pairing value is empty or malformed")]
pub enum CompanionPairingDigestError {
    Length,
    #[non_exhaustive]
    Encoding(#[source] nook_auth2::ValidationError),
    #[non_exhaustive]
    Case(#[source] nook_auth2::ValidationError),
}

impl TryFrom<String> for CompanionPairingProviderManifestDigest {
    type Error = CompanionPairingDigestError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        // The general digest parser permits surrounding whitespace. Pairing never does.
        match value.len() {
            64 => Sha256Hex::try_from(value)
                .map_err(CompanionPairingDigestError::Encoding)?
                .try_into(),
            _ => Err(CompanionPairingDigestError::Length),
        }
    }
}

impl TryFrom<Sha256Hex> for CompanionPairingProviderManifestDigest {
    type Error = CompanionPairingDigestError;

    fn try_from(value: Sha256Hex) -> Result<Self, Self::Error> {
        value
            .require_lowercase()
            .map_err(CompanionPairingDigestError::Case)?;
        Ok(Self(value))
    }
}

impl PartialEq<Sha256Hex> for CompanionPairingProviderManifestDigest {
    fn eq(&self, actual: &Sha256Hex) -> bool {
        let Self(expected) = self;
        expected == actual
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CompanionPairingInstallation {
    pub extension_runtime_id: String,
    pub app_id: String,
    pub encryption_public_key: String,
    pub signing_public_key: String,
    pub installation_label: String,
}

impl CompanionPairingInstallation {
    fn validate(&self) -> Result<(), CompanionPairingError> {
        if [
            &self.extension_runtime_id,
            &self.app_id,
            &self.encryption_public_key,
            &self.signing_public_key,
            &self.installation_label,
        ]
        .into_iter()
        .any(|value| value.trim().is_empty())
        {
            return Err(CompanionPairingError::InvalidValue);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CompanionPairingRequest {
    pub request_id: String,
    pub nonce: String,
    pub issued_at: CompanionPairingEpochMilliseconds,
    pub expires_at: CompanionPairingEpochMilliseconds,
    pub vault_type: ExtensionPairingVaultType,
    pub installation: CompanionPairingInstallation,
    pub scopes: Vec<ExtensionConnectScope>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CompanionPairingIssue {
    pub request_id: String,
    pub nonce: String,
    pub issued_at: CompanionPairingEpochMilliseconds,
    pub expires_at: CompanionPairingEpochMilliseconds,
    pub vault_type: ExtensionPairingVaultType,
    pub extension_runtime_id: String,
    pub installation_label: String,
    pub scopes: Vec<ExtensionConnectScope>,
}

impl CompanionPairingIssue {
    pub fn bind(
        self,
        installation: CompanionPairingInstallation,
    ) -> Result<CompanionExtensionPairingEndpoint, CompanionPairingError> {
        match self.expires_at {
            expires if expires <= self.issued_at => {
                return Err(CompanionPairingError::InvalidValue);
            }
            _ => {}
        }
        CompanionExtensionPairingEndpoint::issue(CompanionPairingRequest {
            request_id: self.request_id,
            nonce: self.nonce,
            issued_at: self.issued_at,
            expires_at: self.expires_at,
            vault_type: self.vault_type,
            installation: CompanionPairingInstallation {
                extension_runtime_id: self.extension_runtime_id,
                installation_label: self.installation_label,
                ..installation
            },
            scopes: self.scopes,
        })
    }
}

impl CompanionPairingRequest {
    fn validate_at(
        &self,
        observed_at: CompanionPairingEpochMilliseconds,
    ) -> Result<(), CompanionPairingError> {
        self.issued_at.validate()?;
        self.expires_at.validate()?;
        observed_at.validate()?;
        self.installation.validate()?;
        if self.request_id.trim().is_empty()
            || self.nonce.trim().is_empty()
            || self.nonce.len() > 128
            || self.nonce.chars().any(char::is_whitespace)
            || self.issued_at > observed_at
        {
            return Err(CompanionPairingError::InvalidValue);
        }
        if self.expires_at <= observed_at {
            return Err(CompanionPairingError::RequestExpired);
        }
        let mut scopes = HashSet::with_capacity(self.scopes.len());
        for scope in &self.scopes {
            if !scopes.insert(*scope) {
                return Err(CompanionPairingError::ScopeMismatch);
            }
        }
        match scopes.get(&ExtensionConnectScope::VaultAccess) {
            Some(_) => {}
            None => return Err(CompanionPairingError::ScopeMismatch),
        }
        Ok(())
    }

    fn validate_binding(&self, actual: &Self) -> Result<(), CompanionPairingError> {
        if self.request_id != actual.request_id
            || self.nonce != actual.nonce
            || self.issued_at != actual.issued_at
            || self.expires_at != actual.expires_at
            || self.vault_type != actual.vault_type
        {
            return Err(CompanionPairingError::RequestMismatch);
        }
        if self.installation != actual.installation {
            return Err(CompanionPairingError::InstallationMismatch);
        }
        if self.scopes != actual.scopes {
            return Err(CompanionPairingError::ScopeMismatch);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CompanionPairingRequestObservation {
    pub request: CompanionPairingRequest,
    pub observed_at: CompanionPairingEpochMilliseconds,
}

/// A request accepted at the endpoint's own observation, never decoded directly.
#[derive(Debug)]
struct LivePairingRequest {
    request: Box<CompanionPairingRequest>,
    observed_at: CompanionPairingEpochMilliseconds,
}

impl TryFrom<CompanionPairingRequestObservation> for LivePairingRequest {
    type Error = CompanionPairingError;

    fn try_from(observation: CompanionPairingRequestObservation) -> Result<Self, Self::Error> {
        let CompanionPairingRequestObservation {
            request,
            observed_at,
        } = observation;
        request.validate_at(observed_at)?;
        Ok(Self {
            request: Box::new(request),
            observed_at,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CompanionPairingWebsiteAuthorization {
    pub request: CompanionPairingRequest,
    pub observed_at: CompanionPairingEpochMilliseconds,
    pub vault_store_id: StoreId,
    pub vault_name: String,
    pub approved_at: ExtensionPairingApprovalEpochMilliseconds,
}

impl CompanionPairingWebsiteAuthorization {
    fn validate_for(
        &self,
        expected: &CompanionPairingRequest,
    ) -> Result<(), CompanionPairingError> {
        self.request.validate_at(self.observed_at)?;
        expected.validate_binding(&self.request)?;
        if self.vault_name.trim().is_empty() {
            return Err(CompanionPairingError::InvalidValue);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CompanionPairingApproval {
    pub request: CompanionPairingRequest,
    pub vault_store_id: StoreId,
    pub vault_name: String,
    pub approved_at: ExtensionPairingApprovalEpochMilliseconds,
    pub provider_manifest_digest: CompanionPairingProviderManifestDigest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum CompanionPairingWebsiteAuthorizationOutcome {
    Approved {
        approval: Box<CompanionPairingApproval>,
    },
    Rejected {
        failure: CompanionPairingFailure,
    },
}

impl CompanionPairingApproval {
    /// Revalidates approval freshness and structure at an effect boundary.
    pub fn revalidate_at(
        &self,
        observed_at: CompanionPairingEpochMilliseconds,
    ) -> Result<(), CompanionPairingError> {
        self.request.validate_at(observed_at)?;
        match self.vault_name.trim() {
            "" => Err(CompanionPairingError::InvalidValue),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CompanionPairingApprovalAttempt {
    pub approval: CompanionPairingApproval,
    pub observed_at: CompanionPairingEpochMilliseconds,
}

#[derive(Debug)]
pub struct CompanionWebsitePairingEndpoint {
    admitted: LivePairingRequest,
}

impl TryFrom<CompanionPairingRequestObservation> for CompanionWebsitePairingEndpoint {
    type Error = CompanionPairingError;

    fn try_from(observation: CompanionPairingRequestObservation) -> Result<Self, Self::Error> {
        Ok(Self {
            admitted: LivePairingRequest::try_from(observation)?,
        })
    }
}

impl CompanionWebsitePairingEndpoint {
    #[must_use]
    pub fn request(&self) -> &CompanionPairingRequest {
        &self.admitted.request
    }

    pub fn authorize(
        self,
        authorization: CompanionPairingWebsiteAuthorization,
    ) -> Result<AuthorizedCompanionWebsitePairing, CompanionPairingError> {
        let expected = self.admitted.request;
        if authorization.observed_at < self.admitted.observed_at {
            return Err(CompanionPairingError::InvalidValue);
        }
        authorization.validate_for(&expected)?;
        Ok(AuthorizedCompanionWebsitePairing(authorization))
    }
}

#[derive(Debug)]
pub struct AuthorizedCompanionWebsitePairing(CompanionPairingWebsiteAuthorization);

impl AuthorizedCompanionWebsitePairing {
    #[must_use]
    pub fn approve(
        self,
        provider_manifest_digest: CompanionPairingProviderManifestDigest,
    ) -> CompanionPairingApproval {
        let Self(authorization) = self;
        CompanionPairingApproval {
            request: authorization.request,
            vault_store_id: authorization.vault_store_id,
            vault_name: authorization.vault_name,
            approved_at: authorization.approved_at,
            provider_manifest_digest,
        }
    }
}

/// Taking approval authority consumes this endpoint.
///
/// ```compile_fail,E0382
/// use nook_companion_core::CompanionExtensionPairingEndpoint;
/// let replay = |endpoint: CompanionExtensionPairingEndpoint| {
///     endpoint.take_authority();
///     endpoint.take_authority()
/// };
/// ```
#[derive(Debug)]
pub struct CompanionExtensionPairingEndpoint {
    issued: LivePairingRequest,
}

impl CompanionExtensionPairingEndpoint {
    pub fn issue(request: CompanionPairingRequest) -> Result<Self, CompanionPairingError> {
        let issued = LivePairingRequest::try_from(CompanionPairingRequestObservation {
            observed_at: request.issued_at,
            request,
        })?;
        Ok(Self { issued })
    }

    #[must_use]
    pub fn request(&self) -> &CompanionPairingRequest {
        &self.issued.request
    }

    #[must_use]
    pub fn take_authority(self) -> ConsumedCompanionPairingAuthority {
        ConsumedCompanionPairingAuthority {
            issued: self.issued,
        }
    }
}

#[derive(Debug)]
pub struct ConsumedCompanionPairingAuthority {
    issued: LivePairingRequest,
}

impl ConsumedCompanionPairingAuthority {
    pub fn authorize_approval(
        self,
        attempt: CompanionPairingApprovalAttempt,
    ) -> Result<AuthorizedCompanionPairingApproval, CompanionPairingError> {
        attempt.approval.revalidate_at(attempt.observed_at)?;
        self.issued
            .request
            .validate_binding(&attempt.approval.request)?;
        Ok(AuthorizedCompanionPairingApproval(attempt.approval))
    }
}

#[derive(Debug)]
pub struct AuthorizedCompanionPairingApproval(CompanionPairingApproval);

impl AuthorizedCompanionPairingApproval {
    #[must_use]
    pub fn approval(&self) -> &CompanionPairingApproval {
        let Self(approval) = self;
        approval
    }

    #[must_use]
    pub fn admit(self) -> AdmittedCompanionPairingApproval {
        let Self(approval) = self;
        AdmittedCompanionPairingApproval { approval }
    }
}

/// Opaque proof that one exact pairing approval consumed its request authority.
#[derive(Debug)]
pub struct AdmittedCompanionPairingApproval {
    approval: CompanionPairingApproval,
}

impl AdmittedCompanionPairingApproval {
    #[must_use]
    pub fn approval(&self) -> &CompanionPairingApproval {
        &self.approval
    }
}

impl From<AdmittedCompanionPairingApproval> for CompanionPairingApproval {
    fn from(admitted: AdmittedCompanionPairingApproval) -> Self {
        admitted.approval
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct PairingFixture;

    impl PairingFixture {
        fn epoch(value: &str) -> anyhow::Result<CompanionPairingEpochMilliseconds> {
            Ok(serde_json::from_str(value)?)
        }

        fn provider_manifest_digest() -> anyhow::Result<CompanionPairingProviderManifestDigest> {
            Ok(CompanionPairingProviderManifestDigest::try_from(
                "a".repeat(64),
            )?)
        }

        fn request() -> anyhow::Result<CompanionPairingRequest> {
            Ok(CompanionPairingRequest {
                request_id: "request-1".to_owned(),
                nonce: "nonce-1".to_owned(),
                issued_at: Self::epoch("100")?,
                expires_at: Self::epoch("200")?,
                vault_type: ExtensionPairingVaultType::Simple,
                installation: CompanionPairingInstallation {
                    extension_runtime_id: "runtime-1".to_owned(),
                    app_id: "app-1".to_owned(),
                    encryption_public_key: "age1extension".to_owned(),
                    signing_public_key: "signing-1".to_owned(),
                    installation_label: "Nook Extension".to_owned(),
                },
                scopes: vec![
                    ExtensionConnectScope::VaultAccess,
                    ExtensionConnectScope::PasswordFilling,
                    ExtensionConnectScope::SyncProviderCredentials,
                ],
            })
        }

        fn authorization() -> anyhow::Result<CompanionPairingWebsiteAuthorization> {
            Ok(CompanionPairingWebsiteAuthorization {
                request: Self::request()?,
                observed_at: Self::epoch("150")?,
                vault_store_id: StoreId::before_genesis_placeholder(),
                vault_name: "Personal".to_owned(),
                approved_at: serde_json::from_str("100")?,
            })
        }

        fn approval() -> anyhow::Result<CompanionPairingApproval> {
            Ok(CompanionPairingApproval {
                request: Self::request()?,
                vault_store_id: StoreId::before_genesis_placeholder(),
                vault_name: "Personal".to_owned(),
                approved_at: serde_json::from_str("100")?,
                provider_manifest_digest: Self::provider_manifest_digest()?,
            })
        }

        fn assert_invalid_epoch_domains() -> anyhow::Result<()> {
            for invalid in ["0", "-1", "1.5", "9007199254740992"] {
                let wire = serde_json::to_string(&Self::request()?)?
                    .replace("\"issuedAt\":100.0", &format!("\"issuedAt\":{invalid}"));
                let request: CompanionPairingRequest = serde_json::from_str(&wire)?;
                let Err(error) = CompanionExtensionPairingEndpoint::issue(request) else {
                    return Err(anyhow::anyhow!("invalid epoch was admitted"));
                };
                assert_eq!(error, CompanionPairingError::InvalidValue);
                assert_eq!(
                    CompanionPairingFailure::from(error),
                    CompanionPairingFailure::InvalidValue
                );
            }
            let mut request = Self::request()?;
            request.issued_at = CompanionPairingEpochMilliseconds(f64::NAN);
            assert!(matches!(
                CompanionExtensionPairingEndpoint::issue(request),
                Err(CompanionPairingError::InvalidValue)
            ));
            Ok(())
        }

        fn assert_approval_revalidation() -> anyhow::Result<()> {
            let approval = Self::approval()?;
            approval.revalidate_at(Self::epoch("175")?)?;
            assert!(matches!(
                approval.revalidate_at(Self::epoch("200")?),
                Err(CompanionPairingError::RequestExpired)
            ));
            Ok(())
        }
    }

    #[test]
    fn pairing_manifest_requires_canonical_digest_at_decoding() -> anyhow::Result<()> {
        let expected = PairingFixture::provider_manifest_digest()?;
        assert_eq!(
            serde_json::from_str::<CompanionPairingProviderManifestDigest>(
                &serde_json::to_string(&expected)?
            )?,
            expected
        );
        for value in [
            "A".repeat(64),
            "a".repeat(63),
            " ".repeat(64),
            format!(" {}", "a".repeat(64)),
        ] {
            assert!(
                serde_json::from_str::<CompanionPairingProviderManifestDigest>(
                    &serde_json::to_string(&value)?
                )
                .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn epoch_wire_values_receive_typed_domain_rejection() -> anyhow::Result<()> {
        PairingFixture::assert_invalid_epoch_domains()
    }

    #[test]
    fn approval_revalidates_at_effect_time() -> anyhow::Result<()> {
        PairingFixture::assert_approval_revalidation()
    }

    #[test]
    fn manifest_digest_requires_exact_lowercase_hex_even_after_deserialization()
    -> anyhow::Result<()> {
        use nook_auth2::ValidationError;
        use std::error::Error;
        let encoded = "0123456789abcdef".repeat(4);
        let digest = CompanionPairingProviderManifestDigest::try_from(encoded.clone())?;
        assert_eq!(digest, Sha256Hex::try_from(encoded.clone())?);
        assert_ne!(digest, Sha256Hex::try_from(encoded.to_ascii_uppercase())?);
        assert_ne!(digest, Sha256Hex::try_from("a".repeat(64))?);

        for invalid in [
            "a".repeat(63),
            "a".repeat(65),
            "g".repeat(64),
            encoded.to_ascii_uppercase(),
            format!(" {encoded}"),
        ] {
            let Err(error) = CompanionPairingProviderManifestDigest::try_from(invalid.clone())
            else {
                anyhow::bail!("malformed manifest digest accepted");
            };
            assert_eq!(
                error.to_string(),
                "companion pairing value is empty or malformed"
            );
            assert!(!format!("{error:?}").contains(&invalid));
            match invalid.len() {
                64 => assert!(matches!(
                    error
                        .source()
                        .and_then(|cause| cause.downcast_ref::<ValidationError>()),
                    Some(ValidationError::Sha256HexInvalid)
                )),
                _ => assert!(error.source().is_none()),
            }
            assert!(
                serde_json::from_value::<CompanionPairingProviderManifestDigest>(
                    serde_json::Value::String(invalid)
                )
                .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn real_endpoints_compose_without_transport() -> anyhow::Result<()> {
        let request = PairingFixture::request()?;
        let extension = CompanionExtensionPairingEndpoint::issue(request.clone())?;
        let website =
            CompanionWebsitePairingEndpoint::try_from(CompanionPairingRequestObservation {
                request,
                observed_at: PairingFixture::epoch("125")?,
            })?;
        let approval = website
            .authorize(PairingFixture::authorization()?)?
            .approve(PairingFixture::provider_manifest_digest()?);
        let authority = extension.take_authority();
        let authorized = authority.authorize_approval(CompanionPairingApprovalAttempt {
            approval,
            observed_at: PairingFixture::epoch("175")?,
        })?;
        let admitted = authorized.admit();
        assert_eq!(admitted.approval(), &PairingFixture::approval()?);
        Ok(())
    }

    #[test]
    fn invalid_request_admission_does_not_create_an_endpoint() -> anyhow::Result<()> {
        let mut malformed = PairingFixture::request()?;
        malformed.scopes.push(ExtensionConnectScope::VaultAccess);
        assert!(matches!(
            CompanionWebsitePairingEndpoint::try_from(CompanionPairingRequestObservation {
                request: malformed,
                observed_at: PairingFixture::epoch("125")?,
            }),
            Err(CompanionPairingError::ScopeMismatch)
        ));
        let mut expired = PairingFixture::request()?;
        expired.expires_at = PairingFixture::epoch("125")?;
        assert!(matches!(
            CompanionWebsitePairingEndpoint::try_from(CompanionPairingRequestObservation {
                request: expired,
                observed_at: PairingFixture::epoch("125")?,
            }),
            Err(CompanionPairingError::RequestExpired)
        ));
        Ok(())
    }

    #[test]
    fn every_terminal_attempt_consumes_extension_authority() -> anyhow::Result<()> {
        for failure in [
            CompanionPairingFailure::RequestMismatch,
            CompanionPairingFailure::RequestExpired,
            CompanionPairingFailure::InvalidValue,
            CompanionPairingFailure::InstallationMismatch,
            CompanionPairingFailure::ScopeMismatch,
        ] {
            let endpoint = CompanionExtensionPairingEndpoint::issue(PairingFixture::request()?)?;
            let authority = endpoint.take_authority();
            // Taking authority consumes the endpoint; replay is a compile-time error.
            let mut attempt = CompanionPairingApprovalAttempt {
                approval: PairingFixture::approval()?,
                observed_at: PairingFixture::epoch("175")?,
            };
            match failure {
                CompanionPairingFailure::RequestMismatch => {
                    attempt.approval.request.nonce = "nonce-other".to_owned();
                }
                CompanionPairingFailure::RequestExpired => {
                    attempt.observed_at = PairingFixture::epoch("200")?;
                }
                CompanionPairingFailure::InvalidValue => attempt.approval.vault_name.clear(),
                CompanionPairingFailure::InstallationMismatch => {
                    attempt.approval.request.installation.app_id = "app-other".to_owned();
                }
                CompanionPairingFailure::ScopeMismatch => {
                    attempt.approval.request.scopes.pop();
                }
                _ => anyhow::bail!("unsupported terminal failure fixture"),
            }
            let Err(rejected) = authority.authorize_approval(attempt) else {
                anyhow::bail!("terminal attempt was accepted");
            };
            assert_eq!(CompanionPairingFailure::from(rejected), failure);
        }
        Ok(())
    }

    #[test]
    fn website_authorization_consumes_the_endpoint_on_rejection() -> anyhow::Result<()> {
        let request = PairingFixture::request()?;
        let endpoint =
            CompanionWebsitePairingEndpoint::try_from(CompanionPairingRequestObservation {
                request,
                observed_at: PairingFixture::epoch("125")?,
            })?;
        let mut mismatched = PairingFixture::authorization()?;
        mismatched.request.installation.extension_runtime_id = "runtime-other".to_owned();
        match endpoint.authorize(mismatched) {
            Err(CompanionPairingError::InstallationMismatch) => {}
            Err(other) => anyhow::bail!("unexpected authorization failure: {other:?}"),
            Ok(_) => anyhow::bail!("mismatched authorization was accepted"),
        }
        Ok(())
    }
}
