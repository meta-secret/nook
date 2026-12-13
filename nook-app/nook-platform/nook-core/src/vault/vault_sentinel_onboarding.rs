//! Post-genesis Sentinel onboarding packages.
//! Issuance checks structural consistency; recipient admission verifies the delivered share.
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]

mod admission;
mod codec;
mod issuance;
use crate::{
    AgeArmoredCiphertext, AuthProvidersSnapshot, MultiDeviceError, SentinelGenesisRequest,
    SentinelGenesisShareDelivery, StoredSecretRecord,
};
pub use admission::SentinelOnboardingRecipient;
pub use issuance::SentinelOnboardingIssuance;
use serde::{Deserialize, Serialize};
/// Version of the post-genesis Sentinel onboarding package wire format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32")]
pub struct SentinelOnboardingVersion(u32);

impl SentinelOnboardingVersion {
    pub const CURRENT: Self = Self(1);
}

impl From<SentinelOnboardingVersion> for u32 {
    fn from(value: SentinelOnboardingVersion) -> Self {
        value.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unsupported Sentinel onboarding version")]
pub struct UnsupportedSentinelOnboardingVersion;

impl TryFrom<u32> for SentinelOnboardingVersion {
    type Error = UnsupportedSentinelOnboardingVersion;
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: admits the existing numeric wire representation"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            1 => Ok(Self::CURRENT),
            _ => Err(UnsupportedSentinelOnboardingVersion),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SentinelOnboardingPackage {
    pub version: SentinelOnboardingVersion,
    pub request: SentinelGenesisRequest,
    pub delivery: SentinelGenesisShareDelivery,
    pub provider_snapshot: AgeArmoredCiphertext,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptedSentinelOnboarding {
    pub share_record: StoredSecretRecord,
    pub provider_snapshot: AuthProvidersSnapshot,
}

struct OnboardingDelivery<'a> {
    request: &'a SentinelGenesisRequest,
    delivery: &'a SentinelGenesisShareDelivery,
}
impl OnboardingDelivery<'_> {
    fn check(self) -> Result<(), MultiDeviceError> {
        let Self { request, delivery } = self;

        if request.session_id != delivery.session_id
            || request.policy != delivery.policy
            || request.initiator_signing_public_key != delivery.initiator_signing_public_key
        {
            return Err(MultiDeviceError::InvalidSentinelGenesisSession);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{
        SentinelOnboardingPackage, SentinelOnboardingVersion, UnsupportedSentinelOnboardingVersion,
    };
    use crate::{
        ActiveVaultScope, AppKey, AuthProvidersSnapshot, CheckedSentinelGenesisResponse,
        GoogleDriveAuthorization, GoogleDriveFolderId, GoogleDriveProvider, OAuthAccountIdentity,
        OAuthFileProvider, ProviderSecretText, SentinelGenesisRequest,
        SentinelGenesisShareDelivery, SentinelOnboardingIssuance, SentinelOnboardingRecipient,
        SigningIdentity, StorageProvider, StoredProvider,
    };
    use std::io::Error as IoError;

    pub(super) struct OnboardingFixture {
        pub(super) member: AppKey,
        pub(super) request: SentinelGenesisRequest,
        pub(super) delivery: SentinelGenesisShareDelivery,
        pub(super) snapshot: AuthProvidersSnapshot,
    }
    impl OnboardingFixture {
        pub(super) fn new() -> anyhow::Result<Self> {
            let owner = AppKey::generate()?;
            let member = AppKey::generate()?;
            let owner_signing = SigningIdentity::generate()?.0;
            let member_signing = SigningIdentity::generate()?.0;
            let session = crate::StartSentinelGenesisArgs {
                label: "Owner".to_owned(),
                participant_count: 2.into(),
                threshold: 2.into(),
            }
            .start(&owner, &owner_signing)?;
            let response = session
                .request()
                .prepare_response(crate::SentinelGenesisResponder {
                    identity: &member,
                    signing_key: member_signing.signing_key(),
                    label: "Member".to_owned(),
                })
                .and_then(CheckedSentinelGenesisResponse::sign)?;
            let session = session.collect(response)?;
            let request = session.request().clone();
            let store_id = crate::StoreId::generate()?;
            let issued = session
                .prepare(owner_signing.signing_key())?
                .issue(&store_id)?;
            let delivery = issued
                .deliveries
                .into_iter()
                .find(|delivery| delivery.device_id == *member.app_id())
                .ok_or_else(|| IoError::other("member delivery must exist"))?;

            Ok(Self {
                member,
                request,
                delivery,
                snapshot: Self::snapshot(store_id.as_str())?,
            })
        }
        fn snapshot(store_id: &str) -> anyhow::Result<AuthProvidersSnapshot> {
            Ok(AuthProvidersSnapshot {
                providers: vec![StorageProvider::fixture(
                    "drive-1",
                    StoredProvider::OauthFile(OAuthFileProvider::GoogleDrive(
                        GoogleDriveProvider {
                            authorization: GoogleDriveAuthorization::fixture(
                                "member-secret-token",
                            )?,
                            account: OAuthAccountIdentity::Unknown,
                            folder_id: GoogleDriveFolderId::parse("vault-folder")?,
                        },
                    )),
                )],
                active_vault_store_id: ActiveVaultScope::StoreId(store_id.to_owned()),
            })
        }
        pub(super) fn package(&self) -> anyhow::Result<SentinelOnboardingPackage> {
            Ok(SentinelOnboardingIssuance {
                request: self.request.clone(),
                delivery: self.delivery.clone(),
                provider_snapshot: &self.snapshot,
            }
            .create()?)
        }
    }

    #[test]
    fn onboarding_version_preserves_scalar_and_rejects_unsupported_values() -> anyhow::Result<()> {
        assert_eq!(
            SentinelOnboardingVersion::try_from(u32::MAX),
            Err(UnsupportedSentinelOnboardingVersion)
        );
        let encoded = serde_json::to_string(&SentinelOnboardingVersion::CURRENT)?;
        assert_eq!(encoded, "1");
        assert_eq!(
            serde_json::from_str::<SentinelOnboardingVersion>(&encoded)?,
            SentinelOnboardingVersion::CURRENT
        );
        for invalid in ["0", "2", "4294967296"] {
            assert!(serde_json::from_str::<SentinelOnboardingVersion>(invalid).is_err());
        }
        Ok(())
    }
    #[test]
    fn member_package_round_trips_share_and_provider_for_exact_device() -> anyhow::Result<()> {
        let fixture = OnboardingFixture::new()?;
        let package = fixture.package()?;
        let encoded = serde_json::to_string(&package)?;
        assert!(!encoded.contains("member-secret-token"));
        let compact = package.encode()?;
        let decoded = SentinelOnboardingPackage::decode(&compact)?;
        assert_eq!(decoded, package);
        let accepted = SentinelOnboardingRecipient {
            package: &decoded,
            identity: &fixture.member,
        }
        .accept()?;
        assert!(
            accepted
                .share_record
                .key
                .as_str()
                .starts_with("sentinel_share:")
        );
        let Some(provider) = accepted.provider_snapshot.providers.first() else {
            anyhow::bail!("the provider snapshot fixture holds one provider");
        };
        assert_eq!(
            provider
                .provider
                .secrets()
                .into_iter()
                .map(ProviderSecretText::expose)
                .collect::<Vec<_>>(),
            vec!["member-secret-token"]
        );
        Ok(())
    }
}
