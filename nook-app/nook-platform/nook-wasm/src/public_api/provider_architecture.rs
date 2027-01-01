use super::NookProviderSelection;
use crate::NookError;
use crate::{NookEnrollmentProvider, NookProviderReplicationCapability, NookVaultArchitecture};
use crate::{TypedInput, TypedOutput};
use nook_core::{EnrollmentAudience, ProviderEnrollmentRequest, SharedEnrollmentAudience};
use nook_core::{
    ICloudShareRole, ICloudShareTargetId, ICloudSharedTarget, ProviderDraft, VaultArchitecture,
};
use nook_core::{
    OnboardingType, ProviderReplicationCapability, ProviderSelectionPolicy,
    ProviderSelectionRequest,
};
use wasm_bindgen::prelude::wasm_bindgen;

/// A Google sign-in applied to the draft being set up.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn apply_google_drive_sign_in(
    request: &tsify::Ts<nook_core::GoogleDriveSignInRequest>,
) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
    let request = request.decode()?;
    Ok(request.apply().encode()?)
}

/// A `CloudKit` sign-in applied to the draft being set up.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn apply_icloud_sign_in(
    request: &tsify::Ts<nook_core::ICloudSignInRequest>,
) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
    let request = request.decode()?;
    Ok(request.apply().encode()?)
}

/// The vault folder a Google Drive draft connects through.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn bind_google_drive_folder(
    request: &tsify::Ts<nook_core::GoogleDriveFolderBinding>,
) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
    let request = request.decode()?;
    Ok(request.apply()?.encode()?)
}

/// The `CloudKit` share an iCloud draft connects through.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn bind_icloud_share(
    request: &tsify::Ts<nook_core::ICloudShareBinding>,
) -> Result<tsify::Ts<ProviderDraft>, crate::NookRejection> {
    let request = request.decode()?;
    Ok(request.apply()?.encode()?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn create_icloud_shared_storage_target(
    role: &str,
    zone_name: &str,
    owner_record_name: &str,
    root_record_name: &str,
    short_guid: &str,
) -> Result<tsify::Ts<ICloudShareTargetId>, crate::NookRejection> {
    let role = role.trim();
    let role = role
        .parse::<ICloudShareRole>()
        .map_err(|_| NookError::invariant(&format!("Unknown iCloud share role: {role}")))?;
    let share = ICloudShareTargetId::try_from(&ICloudSharedTarget::new(
        role,
        zone_name,
        owner_record_name,
        root_record_name,
        short_guid,
    )?)?;
    Ok(share.encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn parse_icloud_shared_storage_target(
    storage_target_id: &str,
) -> Result<tsify::Ts<nook_core::ICloudSharedTarget>, crate::NookRejection> {
    let result = Ok::<_, crate::NookError>(ICloudSharedTarget::try_from(storage_target_id)?)?;
    Ok(result.encode()?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn default_vault_architecture() -> NookVaultArchitecture {
    NookVaultArchitecture::from(VaultArchitecture::default())
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn validate_vault_architecture(
    architecture: &NookVaultArchitecture,
) -> Result<NookVaultArchitecture, crate::NookRejection> {
    <&VaultArchitecture>::from(architecture).validate()?;
    Ok(architecture.clone())
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn vault_architecture_onboarding_type(
    architecture: &NookVaultArchitecture,
) -> Result<nook_core::OnboardingType, crate::NookRejection> {
    let architecture: &VaultArchitecture = architecture.into();
    architecture.validate()?;
    Ok(OnboardingType::from(architecture.replication_type))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_onboarding_type(
    provider: &tsify::Ts<nook_core::StorageProvider>,
    architecture: &NookVaultArchitecture,
) -> Result<nook_core::OnboardingType, crate::NookRejection> {
    let provider = provider.decode()?;

    let architecture: &VaultArchitecture = architecture.into();
    Ok(provider.onboarding_type(architecture)?)
}

#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn vault_architecture_can_create_secret(
    architecture: &NookVaultArchitecture,
) -> Result<bool, crate::NookRejection> {
    let architecture: &VaultArchitecture = architecture.into();
    architecture.validate()?;
    Ok(architecture.can_create_secret())
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_replication_capability(
    provider: &tsify::Ts<nook_core::StorageProvider>,
) -> Result<NookProviderReplicationCapability, crate::NookRejection> {
    let provider = provider.decode()?;

    Ok(NookProviderReplicationCapability::from(
        nook_core::ProviderReplicationCapability::from(&provider),
    ))
}

/// What a provider kind can replicate, before any row of it exists.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_kind_replication_capability(
    kind: &tsify::Ts<nook_core::ProviderKind>,
) -> Result<NookProviderReplicationCapability, crate::NookRejection> {
    let kind = kind.decode()?;
    Ok(NookProviderReplicationCapability::from(
        ProviderReplicationCapability::from(kind),
    ))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn validate_provider_replication(
    provider: &tsify::Ts<nook_core::StorageProvider>,
    replication_type: nook_core::ReplicationType,
) -> Result<NookProviderReplicationCapability, crate::NookRejection> {
    let provider = provider.decode()?;

    Ok(NookProviderReplicationCapability::from(
        provider.validate_replication(replication_type)?,
    ))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_carries_device_join(
    provider: &tsify::Ts<nook_core::StorageProvider>,
) -> Result<bool, crate::NookRejection> {
    let provider = provider.decode()?;

    Ok(nook_core::DeviceJoinReach::from(&provider) == nook_core::DeviceJoinReach::OtherDevices)
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_supports_replication(
    provider: &tsify::Ts<nook_core::StorageProvider>,
    replication_type: nook_core::ReplicationType,
) -> Result<nook_core::ReplicationSupport, crate::NookRejection> {
    let provider = provider.decode()?;

    Ok(provider.replication_support(replication_type))
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn first_compatible_provider_id(
    snapshot: &tsify::Ts<nook_core::AuthProvidersSnapshot>,
    replication_type: nook_core::ReplicationType,
) -> Result<NookProviderSelection, crate::NookRejection> {
    let snapshot = snapshot.decode()?;
    let result = {
        NookProviderSelection(
            ProviderSelectionRequest {
                providers: &snapshot.providers,
                replication_type,
                policy: ProviderSelectionPolicy::FirstCompatible,
            }
            .select(),
        )
    };
    Ok(result)
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn first_compatible_provider_id_preferred(
    snapshot: &tsify::Ts<nook_core::AuthProvidersSnapshot>,
    replication_type: nook_core::ReplicationType,
    preferred_id: &str,
) -> Result<NookProviderSelection, crate::NookRejection> {
    let snapshot = snapshot.decode()?;
    let result = {
        NookProviderSelection(
            ProviderSelectionRequest {
                providers: &snapshot.providers,
                replication_type,
                policy: ProviderSelectionPolicy::Prefer(preferred_id.into()),
            }
            .select(),
        )
    };
    Ok(result)
}

#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn enrollment_provider_for_architecture(
    provider: &tsify::Ts<nook_core::StorageProvider>,
    architecture: &NookVaultArchitecture,
    credential: &tsify::Ts<nook_core::EnrollmentCredentialChoice>,
) -> Result<NookEnrollmentProvider, crate::NookRejection> {
    let provider = provider.decode()?;
    let credential = credential.decode()?;

    let architecture: &VaultArchitecture = architecture.into();
    Ok(NookEnrollmentProvider::from(
        ProviderEnrollmentRequest {
            provider: &provider,
            architecture,
            audience: EnrollmentAudience::Personal(credential),
        }
        .build()?,
    ))
}

/// Credential-free device invite for a shared Google Drive or iCloud provider.
/// `joiner_identity` is the authorized account (email) picked from the
/// provider's access list; the target comes from the saved provider row.
#[wasm_bindgen]
#[allow(clippy::needless_pass_by_value)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn enrollment_shared_provider_for_architecture(
    provider: &tsify::Ts<nook_core::StorageProvider>,
    architecture: &NookVaultArchitecture,
    joiner_identity: &str,
) -> Result<NookEnrollmentProvider, crate::NookRejection> {
    let provider = provider.decode()?;

    let architecture: &VaultArchitecture = architecture.into();
    Ok(NookEnrollmentProvider::from(
        ProviderEnrollmentRequest {
            provider: &provider,
            architecture,
            audience: EnrollmentAudience::Shared(SharedEnrollmentAudience { joiner_identity }),
        }
        .build()?,
    ))
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn select_shared_grant_provider(
    request: &tsify::Ts<nook_core::SharedGrantProviderRequest>,
) -> Result<tsify::Ts<nook_core::SharedGrantProviderOutcome>, crate::NookRejection> {
    let request = request.decode()?;
    let result = { request.select() };
    Ok(result.encode()?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn evaluate_sentinel_policy_draft(
    draft: &tsify::Ts<nook_core::SentinelPolicyDraft>,
) -> Result<tsify::Ts<nook_core::SentinelPolicyDraftEvaluation>, crate::NookRejection> {
    let draft = draft.decode()?;
    let result = { draft.evaluate() };
    Ok(result.encode()?)
}
