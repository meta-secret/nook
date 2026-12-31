use super::{NookVaultManager, VaultNameState};
use crate::NookError;
use crate::{TypedInput, TypedOutput};
use nook_companion_core::{
    AdmittedCompanionPairingApproval, CompanionExtensionPairingEndpoint, CompanionPairingApproval,
    CompanionPairingApprovalAttempt, CompanionPairingFailure, CompanionPairingRequest,
    ConsumedCompanionPairingAuthority, ExtensionConnectScope,
};
use nook_core::{ActiveVaultScope, ProviderVaultScope};
use nook_core::{
    AuthProvidersSnapshot, AuthenticatedRecipient, ProviderCredentials, VaultApplication, VaultType,
};
use wasm_bindgen::prelude::wasm_bindgen;

mod activation;
pub use activation::{
    NookCompanionPairingCandidateFailure, NookCompanionPairingCandidateOutcome,
    NookCompanionPairingCandidateOutcomeState, NookPreparedCompanionPairingActivation,
    NookStoredCompanionPairingActivationCandidate,
};

#[wasm_bindgen]
pub struct NookCompanionPairingExtensionEndpoint {
    inner: CompanionExtensionPairingEndpoint,
}

#[wasm_bindgen]
impl NookCompanionPairingExtensionEndpoint {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::needless_pass_by_value)]
    pub fn new(request: &tsify::Ts<CompanionPairingRequest>) -> Result<Self, crate::NookRejection> {
        let request = request.decode()?;

        Ok(Self {
            inner: CompanionExtensionPairingEndpoint::issue(request).map_err(NookError::from)?,
        })
    }

    pub fn request(&self) -> Result<tsify::Ts<CompanionPairingRequest>, crate::NookRejection> {
        let result = self.inner.request().map_err(NookError::from)?;
        Ok(result.encode()?)
    }

    pub fn take_authority(
        self,
    ) -> Result<NookCompanionPairingApprovalAuthority, crate::NookRejection> {
        Ok(NookCompanionPairingApprovalAuthority {
            inner: self.inner.take_authority().map_err(NookError::from)?,
        })
    }
}

#[wasm_bindgen]
pub struct NookCompanionPairingApprovalAuthority {
    inner: ConsumedCompanionPairingAuthority,
}

#[wasm_bindgen]
impl NookCompanionPairingApprovalAuthority {
    /// Side-effect-free admission against identities already present in memory.
    #[allow(clippy::needless_pass_by_value)]
    pub fn prevalidate(
        self,

        manager: &NookVaultManager,

        attempt: &tsify::Ts<CompanionPairingApprovalAttempt>,
        providers: &tsify::Ts<AuthProvidersSnapshot>,
    ) -> Result<NookPrevalidatedCompanionPairingApproval, crate::NookRejection> {
        let providers = providers.decode()?;

        let attempt = attempt.decode()?;

        self.prevalidate_inner(manager, attempt, providers)
            .map_err(Into::into)
    }
}

impl NookCompanionPairingApprovalAuthority {
    fn prevalidate_inner(
        self,
        manager: &NookVaultManager,
        attempt: CompanionPairingApprovalAttempt,
        providers: AuthProvidersSnapshot,
    ) -> Result<NookPrevalidatedCompanionPairingApproval, CompanionPairingFailure> {
        let authorized = self.inner.authorize_approval(attempt)?;
        let approval = authorized.approval();
        let vault_name = match &manager.vault.vault_name {
            VaultNameState::Named(name) => name,
            VaultNameState::Unnamed => {
                return Err(CompanionPairingFailure::VaultMismatch);
            }
        };
        if manager.application != VaultApplication::Extension
            || manager.vault.architecture.vault_type != VaultType::Simple
            || manager.vault.store_id != approval.vault_store_id.as_str()
            || vault_name != &approval.vault_name
        {
            return Err(CompanionPairingFailure::VaultMismatch);
        }
        let identity = manager
            .device_identity()
            .map_err(|_| CompanionPairingFailure::InstallationMismatch)?;
        let signing = &manager.event_log.signing_public_key;
        identity
            .public_key()
            .require_matching_wire_key(&approval.request.installation.encryption_public_key)
            .map_err(|_| CompanionPairingFailure::InstallationMismatch)?;
        if identity.app_id().as_str() != approval.request.installation.app_id
            || matches!(signing, nook_core::DeviceSigningPublicKey::Unavailable)
            || signing.as_str() != approval.request.installation.signing_public_key
        {
            return Err(CompanionPairingFailure::InstallationMismatch);
        }
        if !matches!(&providers.active_vault_store_id, ActiveVaultScope::StoreId(id) if id == approval.vault_store_id.as_str())
            || providers.providers.iter().any(|provider| {
                !matches!(&provider.store_id, ProviderVaultScope::StoreId(id) if id == approval.vault_store_id.as_str())
            })
            || (!approval
                .request
                .scopes
                .contains(&ExtensionConnectScope::SyncProviderCredentials)
                && !providers.providers.is_empty())
        {
            return Err(CompanionPairingFailure::ScopeMismatch);
        }
        let digest = providers
            .companion_pairing_manifest_digest()
            .map_err(|_| CompanionPairingFailure::ProviderManifestMismatch)?;
        if digest.as_str() != approval.provider_manifest_digest.as_str() {
            return Err(CompanionPairingFailure::ProviderManifestMismatch);
        }
        let providers = ProviderCredentials::try_from(providers)
            .map_err(|_| CompanionPairingFailure::ProviderRecipientMismatch)?
            .authenticate_for(&identity)
            .map_err(|_| CompanionPairingFailure::ProviderRecipientMismatch)?;
        Ok(NookPrevalidatedCompanionPairingApproval {
            binding: approval.clone(),
            _approval: authorized.admit(),
            providers,
        })
    }
}

impl From<CompanionPairingFailure> for NookError {
    fn from(failure: CompanionPairingFailure) -> Self {
        use nook_companion_core::CompanionPairingError as Cause;
        Self::CompanionPairing(match failure {
            CompanionPairingFailure::InvalidValue => Cause::InvalidValue,
            CompanionPairingFailure::RequestExpired => Cause::RequestExpired,
            CompanionPairingFailure::RequestMismatch => Cause::RequestMismatch,
            CompanionPairingFailure::AuthorityUnavailable => Cause::AuthorityUnavailable,
            CompanionPairingFailure::InstallationMismatch => Cause::InstallationMismatch,
            CompanionPairingFailure::VaultMismatch => Cause::VaultMismatch,
            CompanionPairingFailure::ScopeMismatch => Cause::ScopeMismatch,
            CompanionPairingFailure::ProviderManifestMismatch => Cause::ProviderManifestMismatch,
            CompanionPairingFailure::ProviderRecipientMismatch => Cause::ProviderRecipientMismatch,
        })
    }
}

/// Opaque proof of a manager-bound approval and its sealed provider snapshot.
#[wasm_bindgen]
pub struct NookPrevalidatedCompanionPairingApproval {
    binding: CompanionPairingApproval,
    _approval: AdmittedCompanionPairingApproval,
    providers: ProviderCredentials<AuthenticatedRecipient>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::WasmFixture;
    use nook_companion_core::{
        CompanionPairingApproval, CompanionPairingEpochMilliseconds, CompanionPairingInstallation,
        CompanionPairingProviderManifestDigest, ExtensionPairingVaultType,
    };
    #[cfg(test)]
    use nook_core::ProviderCredentialRejection;
    use nook_core::StoreId;
    use nook_core::{ActiveVaultScope, AppKey, ProviderVaultScope};
    use tsify::Tsify;
    use wasm_bindgen_test::wasm_bindgen_test;

    struct PairingFixture {
        manager: NookVaultManager,
        request: CompanionPairingRequest,
        approval: CompanionPairingApproval,
        providers: AuthProvidersSnapshot,
    }

    impl PairingFixture {
        fn epoch(value: &str) -> anyhow::Result<CompanionPairingEpochMilliseconds> {
            Ok(serde_json::from_str(value)?)
        }

        fn new(with_provider: bool) -> anyhow::Result<Self> {
            let identity = AppKey::generate()?;
            let (signing, _) = nook_core::SigningIdentity::generate()?;
            let mut manager = NookVaultManager::new();
            manager.application = VaultApplication::Extension;
            manager.vault.store_id = StoreId::before_genesis_placeholder().into_inner();
            manager.vault.vault_name = VaultNameState::Named("Personal".to_owned());
            manager.device.id = identity.app_id().as_str().to_owned();
            manager.device.identity_private_key = identity.secret_string().into_inner().into();
            manager.event_log.signing_public_key = signing.public_key();

            let mut providers = AuthProvidersSnapshot {
                providers: Vec::new(),
                active_vault_store_id: ActiveVaultScope::StoreId(
                    StoreId::before_genesis_placeholder().into_inner(),
                ),
            };
            let mut scopes = vec![ExtensionConnectScope::VaultAccess];
            if with_provider {
                let mut provider =
                    WasmFixture::github_row("github-1", "github_pat_pairing", "nook")?;
                provider.store_id =
                    ProviderVaultScope::StoreId(StoreId::before_genesis_placeholder().into_inner());
                providers.providers.push(provider);
                providers = providers
                    .seal_credentials_for(&identity.public_key())
                    .map_err(ProviderCredentialRejection::into_cause)?
                    .into_handoff();
                scopes.push(ExtensionConnectScope::SyncProviderCredentials);
            }
            let request = CompanionPairingRequest {
                request_id: "request-1".to_owned(),
                nonce: "nonce-1".to_owned(),
                issued_at: Self::epoch("100")?,
                expires_at: Self::epoch("200")?,
                vault_type: ExtensionPairingVaultType::Simple,
                installation: CompanionPairingInstallation {
                    extension_runtime_id: "runtime-1".to_owned(),
                    app_id: identity.app_id().as_str().to_owned(),
                    encryption_public_key: String::from(identity.public_key()),
                    signing_public_key: signing.public_key().as_str().to_owned(),
                    installation_label: "Extension".to_owned(),
                },
                scopes,
            };
            let approval = CompanionPairingApproval {
                request: request.clone(),
                vault_store_id: StoreId::before_genesis_placeholder(),
                vault_name: "Personal".to_owned(),
                approved_at: serde_json::from_str("100")?,
                provider_manifest_digest: CompanionPairingProviderManifestDigest::parse(
                    providers.companion_pairing_manifest_digest()?.as_str(),
                )?,
            };
            Ok(Self {
                manager,
                request,
                approval,
                providers,
            })
        }

        fn prevalidate(
            self,
        ) -> anyhow::Result<Result<NookPrevalidatedCompanionPairingApproval, CompanionPairingFailure>>
        {
            let endpoint = CompanionExtensionPairingEndpoint::issue(self.request)?;
            let authority = endpoint.take_authority()?;
            Ok(
                NookCompanionPairingApprovalAuthority { inner: authority }.prevalidate_inner(
                    &self.manager,
                    CompanionPairingApprovalAttempt {
                        approval: self.approval,
                        observed_at: Self::epoch("150")?,
                    },
                    self.providers,
                ),
            )
        }

        fn align_approval_request(&mut self) {
            self.approval.request.clone_from(&self.request);
        }

        fn refresh_manifest(&mut self) -> anyhow::Result<()> {
            self.approval.provider_manifest_digest = CompanionPairingProviderManifestDigest::parse(
                self.providers.companion_pairing_manifest_digest()?.as_str(),
            )?;
            Ok(())
        }
    }

    #[wasm_bindgen_test]
    fn endpoint_construction_is_side_effect_free_and_preserves_exact_request() -> anyhow::Result<()>
    {
        let issued_at: CompanionPairingEpochMilliseconds = serde_json::from_str("100")?;
        let expires_at: CompanionPairingEpochMilliseconds = serde_json::from_str("200")?;
        let request = CompanionPairingRequest {
            request_id: "request-1".to_owned(),
            nonce: "nonce-1".to_owned(),
            issued_at,
            expires_at,
            vault_type: ExtensionPairingVaultType::Simple,
            installation: nook_companion_core::CompanionPairingInstallation {
                extension_runtime_id: "runtime-1".to_owned(),
                app_id: "app-1".to_owned(),
                encryption_public_key: "age1extension".to_owned(),
                signing_public_key: "signing-1".to_owned(),
                installation_label: "Extension".to_owned(),
            },
            scopes: vec![ExtensionConnectScope::VaultAccess],
        };
        let endpoint = NookCompanionPairingExtensionEndpoint::new(&(request.clone()).into_ts()?)
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        assert_eq!(
            endpoint
                .request()
                .and_then(|value| Ok(value.decode()?))
                .map_err(|error| anyhow::anyhow!("{error:?}"))?,
            request
        );
        let _authority = endpoint
            .take_authority()
            .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        // Consuming the endpoint makes a second authority request unrepresentable.
        Ok(())
    }

    #[wasm_bindgen_test]
    fn real_manager_prevalidates_exact_empty_and_sealed_provider_approvals() -> anyhow::Result<()> {
        for with_provider in [false, true] {
            let fixture = PairingFixture::new(with_provider)?;
            let endpoint =
                NookCompanionPairingExtensionEndpoint::new(&(fixture.request.clone()).into_ts()?)
                    .map_err(|error| anyhow::anyhow!("{error:?}"))?;
            let authority = endpoint
                .take_authority()
                .map_err(|error| anyhow::anyhow!("{error:?}"))?;
            let admitted = authority
                .prevalidate(
                    &fixture.manager,
                    &(CompanionPairingApprovalAttempt {
                        approval: fixture.approval,
                        observed_at: PairingFixture::epoch("150")?,
                    })
                    .into_ts()?,
                    &(fixture.providers).into_ts()?,
                )
                .map_err(|error| anyhow::anyhow!("unexpected rejection: {error:?}"))?;
            assert_eq!(
                admitted.providers.snapshot().active_vault_store_id,
                ActiveVaultScope::StoreId(StoreId::before_genesis_placeholder().into_inner())
            );
            assert_eq!(
                admitted.providers.snapshot().providers.len(),
                usize::from(with_provider)
            );
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn manager_vault_binding_rejects_every_incompatible_state() -> anyhow::Result<()> {
        for case in 0..5 {
            let mut fixture = PairingFixture::new(false)?;
            match case {
                0 => fixture.manager.application = VaultApplication::Simple,
                1 => fixture.manager.vault.architecture.vault_type = VaultType::Sentinel,
                2 => fixture.manager.vault.store_id = "store-other".to_owned(),
                3 => fixture.manager.vault.vault_name = VaultNameState::Named("Other".to_owned()),
                4 => fixture.manager.vault.vault_name = VaultNameState::Unnamed,
                _ => unreachable!(),
            }
            assert!(matches!(
                fixture.prevalidate()?,
                Err(CompanionPairingFailure::VaultMismatch)
            ));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn manager_identity_and_signing_material_are_both_required() -> anyhow::Result<()> {
        for case in 0..3 {
            let mut fixture = PairingFixture::new(false)?;
            match case {
                0 => fixture.manager.device.identity_private_key = Default::default(),
                1 => {
                    fixture.manager.device.identity_private_key =
                        AppKey::generate()?.secret_string().into_inner().into();
                }
                2 => {
                    fixture.manager.event_log.signing_public_key =
                        nook_core::DeviceSigningPublicKey::Unavailable
                }
                _ => unreachable!(),
            }
            assert!(matches!(
                fixture.prevalidate()?,
                Err(CompanionPairingFailure::InstallationMismatch)
            ));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn approval_installation_must_match_manager_keys_exactly() -> anyhow::Result<()> {
        for case in 0..3 {
            let mut fixture = PairingFixture::new(false)?;
            match case {
                0 => fixture.request.installation.app_id = "app-other".to_owned(),
                1 => {
                    fixture.request.installation.encryption_public_key = "age1other".to_owned();
                }
                2 => fixture.request.installation.signing_public_key = "signing-other".to_owned(),
                _ => unreachable!(),
            }
            fixture.align_approval_request();
            assert!(matches!(
                fixture.prevalidate()?,
                Err(CompanionPairingFailure::InstallationMismatch)
            ));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn provider_snapshot_requires_exact_active_and_per_provider_scope() -> anyhow::Result<()> {
        for case in 0..2 {
            let mut fixture = PairingFixture::new(true)?;
            if case == 0 {
                fixture.providers.active_vault_store_id = ActiveVaultScope::Unselected;
            } else {
                fixture
                    .providers
                    .providers
                    .first_mut()
                    .ok_or_else(|| anyhow::anyhow!("provider fixture must be present"))?
                    .store_id = ProviderVaultScope::Unscoped;
            }
            assert!(matches!(
                fixture.prevalidate()?,
                Err(CompanionPairingFailure::ScopeMismatch)
            ));
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn provider_snapshot_requires_explicit_credentials_scope() -> anyhow::Result<()> {
        let mut fixture = PairingFixture::new(true)?;
        fixture
            .request
            .scopes
            .retain(|scope| scope != &ExtensionConnectScope::SyncProviderCredentials);
        fixture.align_approval_request();
        assert!(matches!(
            fixture.prevalidate()?,
            Err(CompanionPairingFailure::ScopeMismatch)
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    fn provider_manifest_substitution_is_rejected_before_recipient_admission() -> anyhow::Result<()>
    {
        let mut fixture = PairingFixture::new(true)?;
        fixture
            .providers
            .providers
            .first_mut()
            .ok_or_else(|| anyhow::anyhow!("provider fixture must be present"))?
            .label = "Substituted".to_owned();
        let Err(failure) = fixture.prevalidate()? else {
            anyhow::bail!("substituted provider must be rejected");
        };
        assert_eq!(failure, CompanionPairingFailure::ProviderManifestMismatch);
        assert_eq!(
            crate::NookRejection::from(failure).failure(),
            nook_core::NookFailure::Vault(nook_core::VaultFailure::CompanionPairing(
                nook_companion_core::CompanionPairingErrorKind::ProviderManifestMismatch
            ))
        );

        Ok(())
    }

    #[wasm_bindgen_test]
    fn sealed_provider_must_authenticate_for_exact_manager_recipient() -> anyhow::Result<()> {
        let mut fixture = PairingFixture::new(true)?;
        let other = AppKey::generate()?;
        let mut replacement = AuthProvidersSnapshot {
            providers: vec![WasmFixture::github_row(
                "github-other",
                "github_pat_other",
                "nook",
            )?],
            active_vault_store_id: ActiveVaultScope::StoreId(
                StoreId::before_genesis_placeholder().into_inner(),
            ),
        };
        replacement
            .providers
            .first_mut()
            .ok_or_else(|| anyhow::anyhow!("replacement provider must be present"))?
            .store_id =
            ProviderVaultScope::StoreId(StoreId::before_genesis_placeholder().into_inner());
        replacement = replacement
            .seal_credentials_for(&other.public_key())
            .map_err(ProviderCredentialRejection::into_cause)?
            .into_handoff();
        fixture.providers = replacement;
        fixture.refresh_manifest()?;
        assert!(matches!(
            fixture.prevalidate()?,
            Err(CompanionPairingFailure::ProviderRecipientMismatch)
        ));
        Ok(())
    }
}
