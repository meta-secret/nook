#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use crate::NookError;
use crate::TypedOutput;
use nook_core::{
    ManagerStoreScopeRef, ProviderJoinerIdentity, ProviderSyncRevision, ProviderSyncRevisionRef,
    SentinelConfiguration, SentinelPolicy, SharedReplication, TotpDigits, VaultArchitecture,
    VaultType,
};
use nook_i18n::keys;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookProviderSyncRevisionState {
    Untracked,
    Tracked,
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookProviderSyncRevision(nook_core::ProviderSyncRevision);

#[wasm_bindgen]
impl NookProviderSyncRevision {
    #[wasm_bindgen]
    #[must_use]
    pub fn untracked() -> Self {
        Self(ProviderSyncRevision::Unknown)
    }

    #[wasm_bindgen]
    #[must_use]
    pub fn tracked(revision: String) -> Self {
        Self(ProviderSyncRevision::Revision(revision))
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn state(&self) -> NookProviderSyncRevisionState {
        match &self.0 {
            ProviderSyncRevision::Unknown => NookProviderSyncRevisionState::Untracked,
            ProviderSyncRevision::Revision(_) => NookProviderSyncRevisionState::Tracked,
        }
    }

    #[wasm_bindgen(getter)]
    pub fn value(&self) -> Result<String, crate::NookRejection> {
        match &self.0 {
            ProviderSyncRevision::Unknown => {
                Err(NookError::invariant("provider revision is untracked").into())
            }
            ProviderSyncRevision::Revision(revision) => Ok(revision.clone()),
        }
    }
}

impl<'a> From<&'a NookProviderSyncRevision> for ProviderSyncRevisionRef<'a> {
    fn from(NookProviderSyncRevision(revision): &'a NookProviderSyncRevision) -> Self {
        match revision {
            ProviderSyncRevision::Unknown => ProviderSyncRevisionRef::Unreported,
            ProviderSyncRevision::Revision(revision) => ProviderSyncRevisionRef::Revision(revision),
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookManagerStoreScopeState {
    Unscoped,
    Scoped,
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookManagerStoreScope(ManagerStoreScope);

#[derive(Clone)]
enum ManagerStoreScope {
    Unscoped,
    Scoped(String),
}

#[wasm_bindgen]
impl NookManagerStoreScope {
    #[wasm_bindgen]
    #[must_use]
    pub fn unscoped() -> Self {
        Self(ManagerStoreScope::Unscoped)
    }

    #[wasm_bindgen]
    #[must_use]
    pub fn scoped(store_id: String) -> Self {
        Self(ManagerStoreScope::Scoped(store_id))
    }

    #[wasm_bindgen(getter)]
    #[must_use]
    pub fn state(&self) -> NookManagerStoreScopeState {
        match &self.0 {
            ManagerStoreScope::Unscoped => NookManagerStoreScopeState::Unscoped,
            ManagerStoreScope::Scoped(_) => NookManagerStoreScopeState::Scoped,
        }
    }

    #[wasm_bindgen(getter, js_name = storeId)]
    pub fn store_id(&self) -> Result<String, crate::NookRejection> {
        match &self.0 {
            ManagerStoreScope::Unscoped => {
                Err(NookError::invariant("manager store scope is unscoped").into())
            }
            ManagerStoreScope::Scoped(store_id) => Ok(store_id.clone()),
        }
    }
}

impl<'a> From<&'a NookManagerStoreScope> for ManagerStoreScopeRef<'a> {
    fn from(NookManagerStoreScope(scope): &'a NookManagerStoreScope) -> Self {
        match scope {
            ManagerStoreScope::Unscoped => ManagerStoreScopeRef::Unscoped,
            ManagerStoreScope::Scoped(store_id) => ManagerStoreScopeRef::Store(store_id),
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, derive_more::From)]
pub struct NookVaultArchitecture(nook_core::VaultArchitecture);

#[wasm_bindgen]
impl NookVaultArchitecture {
    #[wasm_bindgen]
    pub fn draft(
        device_mode: nook_core::DeviceMode,
        vault_type: nook_core::VaultType,
        replication_type: nook_core::ReplicationType,
    ) -> Result<Self, crate::NookRejection> {
        Ok(Self(VaultArchitecture::draft(
            device_mode,
            vault_type,
            replication_type,
        )?))
    }

    #[wasm_bindgen]
    #[allow(clippy::needless_pass_by_value)]
    pub fn simple(
        device_mode: nook_core::DeviceMode,
        replication_type: nook_core::ReplicationType,
    ) -> Result<Self, crate::NookRejection> {
        let architecture = nook_core::VaultArchitecture {
            device_mode,
            vault_type: VaultType::Simple,
            replication_type,
            sentinel: SentinelConfiguration::Disabled,
        };
        architecture.validate()?;
        Ok(Self(architecture))
    }

    #[wasm_bindgen]
    #[allow(clippy::needless_pass_by_value)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `sentinel` count through a JavaScript Number scalar"
        )
    )]
    pub fn sentinel(
        device_mode: nook_core::DeviceMode,
        replication_type: nook_core::ReplicationType,
        threshold: u8,
        required_participants: u8,
        ready_participants: u8,
    ) -> Result<Self, crate::NookRejection> {
        let architecture = nook_core::VaultArchitecture {
            device_mode,
            vault_type: VaultType::Sentinel,
            replication_type,
            sentinel: SentinelConfiguration::Enabled(nook_core::SentinelPolicy {
                threshold: threshold.into(),
                required_participants: required_participants.into(),
                ready_participants: ready_participants.into(),
            }),
        };
        architecture.validate()?;
        Ok(Self(architecture))
    }

    #[wasm_bindgen(getter, js_name = device_mode)]
    pub fn device_mode(&self) -> nook_core::DeviceMode {
        self.0.device_mode
    }

    #[wasm_bindgen(getter, js_name = vault_type)]
    pub fn vault_type(&self) -> nook_core::VaultType {
        self.0.vault_type
    }

    #[wasm_bindgen(getter, js_name = replication_type)]
    pub fn replication_type(&self) -> nook_core::ReplicationType {
        self.0.replication_type
    }

    #[wasm_bindgen(getter, js_name = sentinel_threshold)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `sentinel_threshold` count through a JavaScript Number scalar"
        )
    )]
    pub fn sentinel_threshold(&self) -> Result<u8, crate::NookRejection> {
        let Self(architecture) = self;
        Ok(SentinelPolicy::try_from(architecture.sentinel)?
            .threshold
            .into())
    }

    #[wasm_bindgen(getter, js_name = sentinel_required_participants)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `sentinel_required_participants` count through a JavaScript Number scalar"
        )
    )]
    pub fn sentinel_required_participants(&self) -> Result<u8, crate::NookRejection> {
        let Self(architecture) = self;
        Ok(SentinelPolicy::try_from(architecture.sentinel)?
            .required_participants
            .into())
    }

    #[wasm_bindgen(getter, js_name = sentinel_ready_participants)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `sentinel_ready_participants` count through a JavaScript Number scalar"
        )
    )]
    pub fn sentinel_ready_participants(&self) -> Result<u8, crate::NookRejection> {
        let Self(architecture) = self;
        Ok(SentinelPolicy::try_from(architecture.sentinel)?
            .ready_participants
            .into())
    }
}

impl<'a> From<&'a NookVaultArchitecture> for &'a VaultArchitecture {
    fn from(NookVaultArchitecture(architecture): &'a NookVaultArchitecture) -> Self {
        architecture
    }
}

#[wasm_bindgen]
#[derive(derive_more::From)]
pub struct NookProviderReplicationCapability(nook_core::ProviderReplicationCapability);

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookProviderJoinerIdentityState {
    NotRequired,
    Required,
}

#[wasm_bindgen]
impl NookProviderReplicationCapability {
    /// The provider kind the capability belongs to.
    #[wasm_bindgen(getter)]
    pub fn kind(&self) -> Result<tsify::Ts<nook_core::ProviderKind>, crate::NookRejection> {
        Ok(self.0.kind.encode()?)
    }

    /// The translation key of the label a provider picker shows for this
    /// capability; Rust chooses it.
    #[wasm_bindgen(getter, js_name = labelKey)]
    #[must_use]
    pub fn label_key(&self) -> String {
        let Self(capability) = self;
        keys::ProviderPickerKey::from(capability)
            .as_str()
            .to_owned()
    }

    /// Whether the provider replicates vaults of `replication`.
    #[wasm_bindgen]
    #[must_use]
    pub fn supports(
        &self,
        replication: nook_core::ReplicationType,
    ) -> nook_core::ReplicationSupport {
        self.0.supports(replication)
    }

    /// Whom a shared invite names. A provider without shared replication
    /// names no one.
    #[wasm_bindgen(getter, js_name = sharedJoinerIdentityState)]
    pub fn shared_joiner_identity_state(&self) -> NookProviderJoinerIdentityState {
        match self.0.shared {
            SharedReplication::Supported(ProviderJoinerIdentity::Required(_)) => {
                NookProviderJoinerIdentityState::Required
            }
            SharedReplication::Supported(ProviderJoinerIdentity::NotRequired)
            | SharedReplication::Unsupported => NookProviderJoinerIdentityState::NotRequired,
        }
    }

    #[wasm_bindgen(getter, js_name = sharedJoinerIdentity)]
    pub fn shared_joiner_identity(&self) -> Result<String, crate::NookRejection> {
        match self.0.shared {
            SharedReplication::Supported(ProviderJoinerIdentity::Required(kind)) => {
                Ok(<&str>::from(kind).to_owned())
            }
            SharedReplication::Supported(ProviderJoinerIdentity::NotRequired)
            | SharedReplication::Unsupported => {
                Err(NookError::invariant("shared joiner identity is not required").into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{DeviceMode, ReplicationType};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn revision_and_store_scope_wrappers_project_presence_and_values()
    -> Result<(), crate::NookRejection> {
        let unknown = NookProviderSyncRevision::untracked();
        assert_eq!(unknown.state(), NookProviderSyncRevisionState::Untracked);
        assert!(matches!(
            ProviderSyncRevisionRef::from(&unknown),
            ProviderSyncRevisionRef::Unreported
        ));

        let tracked = NookProviderSyncRevision::tracked("r-7".into());
        assert_eq!(tracked.state(), NookProviderSyncRevisionState::Tracked);
        assert_eq!(tracked.value()?, "r-7");
        assert!(matches!(
            ProviderSyncRevisionRef::from(&tracked),
            ProviderSyncRevisionRef::Revision("r-7")
        ));

        let unscoped = NookManagerStoreScope::unscoped();
        assert_eq!(unscoped.state(), NookManagerStoreScopeState::Unscoped);
        assert!(matches!(
            ManagerStoreScopeRef::from(&unscoped),
            ManagerStoreScopeRef::Unscoped
        ));

        let scoped = NookManagerStoreScope::scoped("store-1".into());
        assert_eq!(scoped.state(), NookManagerStoreScopeState::Scoped);
        assert_eq!(scoped.store_id()?, "store-1");
        assert!(matches!(
            ManagerStoreScopeRef::from(&scoped),
            ManagerStoreScopeRef::Store("store-1")
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    fn vault_architecture_wrappers_project_simple_and_sentinel_policy()
    -> Result<(), crate::NookRejection> {
        let simple =
            NookVaultArchitecture::simple(DeviceMode::Standard, ReplicationType::Personal)?;
        assert_eq!(simple.device_mode(), DeviceMode::Standard);
        assert_eq!(simple.vault_type(), VaultType::Simple);
        assert_eq!(simple.replication_type(), ReplicationType::Personal);

        let sentinel = NookVaultArchitecture::sentinel(
            DeviceMode::AntiHacker,
            ReplicationType::Shared,
            2,
            3,
            1,
        )?;
        assert_eq!(sentinel.device_mode(), DeviceMode::AntiHacker);
        assert_eq!(sentinel.vault_type(), VaultType::Sentinel);
        assert_eq!(sentinel.replication_type(), ReplicationType::Shared);
        assert_eq!(sentinel.sentinel_threshold()?, 2);
        assert_eq!(sentinel.sentinel_required_participants()?, 3);
        assert_eq!(sentinel.sentinel_ready_participants()?, 1);
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use nook_core::{
        DeviceMode, OAuthFilePreset, ProviderKind, ProviderReplicationCapability,
        ReplicationSupport, ReplicationType,
    };
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn core_projection_wrappers_execute_success_and_rejection_paths_in_wasm() {
        let untracked = NookProviderSyncRevision::untracked();
        assert!(untracked.value().is_err());
        let tracked = NookProviderSyncRevision::tracked("rev-1".into());
        assert_eq!(tracked.value().unwrap(), "rev-1");
        let unscoped = NookManagerStoreScope::unscoped();
        assert!(unscoped.store_id().is_err());
        let scoped = NookManagerStoreScope::scoped("store-1".into());
        assert_eq!(scoped.store_id().unwrap(), "store-1");

        let draft = NookVaultArchitecture::draft(
            DeviceMode::Standard,
            nook_core::VaultType::Simple,
            ReplicationType::Personal,
        )
        .unwrap();
        assert_eq!(draft.vault_type(), nook_core::VaultType::Simple);
        let simple =
            NookVaultArchitecture::simple(DeviceMode::Standard, ReplicationType::Personal).unwrap();
        assert!(simple.sentinel_threshold().is_err());
        let sentinel = NookVaultArchitecture::sentinel(
            DeviceMode::AntiHacker,
            ReplicationType::Shared,
            2,
            3,
            1,
        )
        .unwrap();
        assert_eq!(sentinel.sentinel_threshold().unwrap(), 2);
        assert_eq!(sentinel.sentinel_required_participants().unwrap(), 3);
        assert_eq!(sentinel.sentinel_ready_participants().unwrap(), 1);
    }

    #[wasm_bindgen_test]
    fn the_capability_wrapper_names_its_kind_support_and_joiner() -> Result<(), crate::NookRejection>
    {
        let local = NookProviderReplicationCapability::from(ProviderReplicationCapability::from(
            ProviderKind::Local,
        ));
        assert_eq!(local.kind()?.to_rust()?, ProviderKind::Local);
        assert_eq!(
            local.supports(ReplicationType::Shared),
            ReplicationSupport::Unsupported
        );
        assert!(local.shared_joiner_identity().is_err());
        let drive = NookProviderReplicationCapability::from(ProviderReplicationCapability::from(
            ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive),
        ));
        assert_eq!(
            drive.supports(ReplicationType::Personal),
            ReplicationSupport::Supported
        );
        assert_eq!(
            drive.shared_joiner_identity_state(),
            NookProviderJoinerIdentityState::Required
        );
        assert_eq!(drive.shared_joiner_identity()?, "email");
        Ok(())
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookAuthenticatorAccount {
    secret_id: String,
    issuer: String,
    account: String,
}

/// Non-secret preview of a validated authenticator enrollment URI.
#[wasm_bindgen]
#[derive(Clone)]
pub struct NookOtpauthPreview {
    issuer: String,
    account: String,
    website_url: String,
    algorithm: String,
    digits: u32,
    period: u32,
}

impl From<nook_core::OtpauthPreview> for NookOtpauthPreview {
    fn from(preview: nook_core::OtpauthPreview) -> Self {
        Self {
            issuer: preview.issuer,
            account: preview.account,
            website_url: preview.website_url,
            algorithm: <&str>::from(preview.algorithm).to_owned(),
            digits: match preview.digits {
                TotpDigits::Six => 6,
                TotpDigits::Seven => 7,
                TotpDigits::Eight => 8,
            },
            period: u32::try_from(u64::from(preview.period)).unwrap_or(u32::MAX),
        }
    }
}

#[wasm_bindgen]
impl NookOtpauthPreview {
    #[wasm_bindgen(getter)]
    pub fn issuer(&self) -> String {
        self.issuer.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn account(&self) -> String {
        self.account.clone()
    }

    #[wasm_bindgen(getter, js_name = websiteUrl)]
    pub fn website_url(&self) -> String {
        self.website_url.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn algorithm(&self) -> String {
        self.algorithm.clone()
    }

    #[wasm_bindgen(getter)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `digits` count through a JavaScript Number scalar"
        )
    )]
    pub fn digits(&self) -> u32 {
        self.digits
    }

    #[wasm_bindgen(getter)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `period` timestamp or duration through a JavaScript Number scalar"
        )
    )]
    pub fn period(&self) -> u32 {
        self.period
    }
}

#[wasm_bindgen]
impl NookAuthenticatorAccount {
    pub(crate) fn from_authenticator(
        id: &nook_core::SecretId,
        authenticator: &nook_core::AuthenticatorSecret,
    ) -> Self {
        Self {
            secret_id: id.to_string(),
            issuer: authenticator.issuer.clone(),
            account: authenticator.account.clone(),
        }
    }

    #[wasm_bindgen(getter, js_name = secretId)]
    pub fn secret_id(&self) -> String {
        self.secret_id.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn issuer(&self) -> String {
        self.issuer.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn account(&self) -> String {
        self.account.clone()
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookPasskeyAccount {
    credential_id: String,
    user_name: String,
    user_display_name: String,
}

impl From<nook_core::PasskeySecretV1> for NookPasskeyAccount {
    fn from(mut value: nook_core::PasskeySecretV1) -> Self {
        let account = Self {
            credential_id: value.credential_id.clone(),
            user_name: value.user_name.clone(),
            user_display_name: value.user_display_name.clone(),
        };
        value.zeroize_plaintext();
        account
    }
}

#[wasm_bindgen]
impl NookPasskeyAccount {
    #[wasm_bindgen(getter, js_name = credentialId)]
    pub fn credential_id(&self) -> String {
        self.credential_id.clone()
    }

    #[wasm_bindgen(getter, js_name = userName)]
    pub fn user_name(&self) -> String {
        self.user_name.clone()
    }

    #[wasm_bindgen(getter, js_name = userDisplayName)]
    pub fn user_display_name(&self) -> String {
        self.user_display_name.clone()
    }
}

#[wasm_bindgen]
pub struct NookPasskeyRegistration {
    credential_id: String,
    client_data_json: String,
    attestation_object: String,
}

#[wasm_bindgen]
impl NookPasskeyRegistration {
    pub(crate) fn new(
        credential_id: String,
        client_data_json: String,
        attestation_object: String,
    ) -> Self {
        Self {
            credential_id,
            client_data_json,
            attestation_object,
        }
    }

    #[wasm_bindgen(getter, js_name = credentialId)]
    pub fn credential_id(&self) -> String {
        self.credential_id.clone()
    }

    #[wasm_bindgen(getter, js_name = clientDataJSON)]
    pub fn client_data_json(&self) -> String {
        self.client_data_json.clone()
    }

    #[wasm_bindgen(getter, js_name = attestationObject)]
    pub fn attestation_object(&self) -> String {
        self.attestation_object.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn transports(&self) -> Vec<String> {
        vec!["internal".to_owned()]
    }
}

#[wasm_bindgen]
pub struct NookPasskeyAssertion {
    credential_id: String,
    client_data_json: String,
    authenticator_data: String,
    signature: String,
    user_handle: String,
}

#[wasm_bindgen]
impl NookPasskeyAssertion {
    pub(crate) fn new(
        credential_id: String,
        client_data_json: String,
        authenticator_data: String,
        signature: String,
        user_handle: String,
    ) -> Self {
        Self {
            credential_id,
            client_data_json,
            authenticator_data,
            signature,
            user_handle,
        }
    }

    #[wasm_bindgen(getter, js_name = credentialId)]
    pub fn credential_id(&self) -> String {
        self.credential_id.clone()
    }

    #[wasm_bindgen(getter, js_name = clientDataJSON)]
    pub fn client_data_json(&self) -> String {
        self.client_data_json.clone()
    }

    #[wasm_bindgen(getter, js_name = authenticatorData)]
    pub fn authenticator_data(&self) -> String {
        self.authenticator_data.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn signature(&self) -> String {
        self.signature.clone()
    }

    #[wasm_bindgen(getter, js_name = userHandle)]
    pub fn user_handle(&self) -> String {
        self.user_handle.clone()
    }
}
