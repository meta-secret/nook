#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use crate::NookError;
use nook_core::{ManualProviderSync, VaultLastSync};
use wasm_bindgen::prelude::wasm_bindgen;

const MAX_SAFE_JAVASCRIPT_INTEGER: f64 = 9_007_199_254_740_991.0;

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookVaultLastSyncState {
    NeverSynced,
    Synced,
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookVaultLastSync(nook_core::VaultLastSync);

#[wasm_bindgen]
impl NookVaultLastSync {
    #[wasm_bindgen]
    pub fn never_synced() -> Self {
        Self(VaultLastSync::NeverSynced)
    }

    #[wasm_bindgen]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `synced` timestamp or duration through a JavaScript Number scalar"
        )
    )]
    pub fn synced(at_unix_milliseconds: f64) -> Result<Self, crate::NookRejection> {
        Self::try_from(at_unix_milliseconds).map_err(Into::into)
    }

    #[wasm_bindgen(getter)]
    pub fn state(&self) -> NookVaultLastSyncState {
        let Self(state) = self;
        match state {
            VaultLastSync::NeverSynced => NookVaultLastSyncState::NeverSynced,
            VaultLastSync::Synced { .. } => NookVaultLastSyncState::Synced,
        }
    }

    #[wasm_bindgen(getter, js_name = syncedAtUnixMilliseconds)]
    #[allow(clippy::cast_precision_loss)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: projects the `synced_at_unix_milliseconds` timestamp or duration through a JavaScript Number scalar"
        )
    )]
    pub fn synced_at_unix_milliseconds(&self) -> Result<f64, crate::NookRejection> {
        let Self(state) = self;
        match state {
            VaultLastSync::Synced {
                at_unix_milliseconds,
            } => Ok(u64::from(*at_unix_milliseconds) as f64),
            VaultLastSync::NeverSynced => {
                Err(NookError::invariant("vault has not completed a synchronization").into())
            }
        }
    }
}

impl TryFrom<f64> for NookVaultLastSync {
    type Error = NookError;

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "FFI boundary: admits exact JavaScript millisecond timestamps"
        )
    )]
    fn try_from(value: f64) -> Result<Self, Self::Error> {
        match value {
            millis
                if (0.0..=MAX_SAFE_JAVASCRIPT_INTEGER).contains(&millis)
                    && millis.fract() == 0.0 =>
            {
                Ok(Self(VaultLastSync::Synced {
                    at_unix_milliseconds: (millis as u64).into(),
                }))
            }
            _ => Err(NookError::InvalidSyncTimestamp),
        }
    }
}

#[wasm_bindgen]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NookManualProviderSyncState {
    Idle,
    Running,
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookManualProviderSync(nook_core::ManualProviderSync);

#[wasm_bindgen]
impl NookManualProviderSync {
    #[wasm_bindgen]
    pub fn idle() -> Self {
        Self(ManualProviderSync::Idle)
    }

    #[wasm_bindgen]
    pub fn running(provider_id: String) -> Self {
        Self(ManualProviderSync::Running { provider_id })
    }

    #[wasm_bindgen(getter)]
    pub fn state(&self) -> NookManualProviderSyncState {
        let Self(state) = self;
        match state {
            ManualProviderSync::Idle => NookManualProviderSyncState::Idle,
            ManualProviderSync::Running { .. } => NookManualProviderSyncState::Running,
        }
    }

    #[wasm_bindgen(getter, js_name = providerId)]
    pub fn provider_id(&self) -> Result<String, crate::NookRejection> {
        let Self(state) = self;
        match state {
            ManualProviderSync::Running { provider_id } => Ok(provider_id.clone()),
            ManualProviderSync::Idle => {
                Err(NookError::invariant("manual provider sync is idle").into())
            }
        }
    }
}

#[cfg(test)]
#[allow(unused_imports)]
mod tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn javascript_timestamp_validation_rejects_lossy_values() {
        assert!(matches!(
            NookVaultLastSync::try_from(MAX_SAFE_JAVASCRIPT_INTEGER),
            Ok(NookVaultLastSync(VaultLastSync::Synced { .. }))
        ));
        for invalid in [
            -1.0,
            1.5,
            f64::NAN,
            f64::INFINITY,
            MAX_SAFE_JAVASCRIPT_INTEGER + 1.0,
        ] {
            assert!(matches!(
                NookVaultLastSync::try_from(invalid),
                Err(NookError::InvalidSyncTimestamp)
            ));
        }
    }

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    fn sync_state_wrappers_project_values_and_reject_missing_data()
    -> Result<(), crate::NookRejection> {
        let never = NookVaultLastSync::never_synced();
        assert_eq!(never.state(), NookVaultLastSyncState::NeverSynced);
        assert!(never.synced_at_unix_milliseconds().is_err());
        let synced = NookVaultLastSync::synced(42.0)?;
        assert_eq!(synced.state(), NookVaultLastSyncState::Synced);
        assert_eq!(synced.synced_at_unix_milliseconds()?, 42.0);

        let idle = NookManualProviderSync::idle();
        assert_eq!(idle.state(), NookManualProviderSyncState::Idle);
        assert!(idle.provider_id().is_err());
        let running = NookManualProviderSync::running("provider-1".into());
        assert_eq!(running.state(), NookManualProviderSyncState::Running);
        assert_eq!(running.provider_id()?, "provider-1");
        Ok(())
    }
}
