//! Glue between `nook_core` data structures and typed wasm exports.

use crate::NookError;
use js_sys::Date;
use nook_core::{
    AppId, AppKey, DevicePublicKey, DeviceSigningPublicKey, IsoTimestamp, JoinRequest,
    MemberFromIdentityRequest, UnlockedVaultMaterial, VaultContent, VaultMember,
};

/// One browser clock observation, rendered only when stamping a record.
pub(crate) struct BrowserTimestamp {
    observed: Date,
}

pub(crate) struct ExtensionApplicant {
    pub(crate) device_id: AppId,
    pub(crate) public_key: DevicePublicKey,
    pub(crate) signing_public_key: DeviceSigningPublicKey,
}

impl BrowserTimestamp {
    pub(crate) fn now() -> Self {
        Self {
            observed: Date::new_0(),
        }
    }

    pub(crate) fn stamp_join(self, applicant: ExtensionApplicant) -> JoinRequest {
        JoinRequest {
            device_id: applicant.device_id,
            public_key: applicant.public_key,
            signing_public_key: applicant.signing_public_key,
            requested_at: self.observed.to_iso_string().into(),
        }
    }

    pub(crate) fn enroll(self, identity: &AppKey) -> VaultMember {
        VaultMember::from(MemberFromIdentityRequest {
            identity,
            enrolled_at: &String::from(self.observed.to_iso_string()),
        })
    }
}

impl TryFrom<BrowserTimestamp> for IsoTimestamp {
    type Error = nook_core::ValidationError;

    fn try_from(timestamp: BrowserTimestamp) -> Result<Self, Self::Error> {
        Self::try_from(String::from(timestamp.observed.to_iso_string()))
    }
}

pub(crate) struct LoadedVault {
    pub(crate) meta: nook_core::VaultMetaState,
    pub(crate) secrets_key: nook_core::SymmetricKey,
    pub(crate) members_key: nook_core::SymmetricKey,
}

/// Named values required by `LoadedVault::unlock`.
#[derive(Clone, Copy)]
pub(crate) struct LoadedVaultUnlockRequest<'a> {
    pub(crate) content: &'a str,
    pub(crate) identity: &'a nook_core::AppKey,
}

impl LoadedVault {
    pub(crate) fn unlock(request: LoadedVaultUnlockRequest<'_>) -> Result<Self, NookError> {
        let LoadedVaultUnlockRequest { content, identity } = request;
        let loaded = UnlockedVaultMaterial::from(VaultContent::from(content).unlock(identity)?);
        Ok(Self {
            meta: loaded.meta,
            secrets_key: loaded.secrets_key,
            members_key: loaded.members_key,
        })
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use crate::NookVaultSyncResult;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    fn conversion_helpers_cover_content_and_empty_projection_paths() -> Result<(), NookError> {
        assert!(
            VaultContent::from("not yaml")
                .requires_genesis(nook_core::VaultGenesisIntent::DetectExisting)
                .is_err()
        );
        assert!(!NookVaultSyncResult::unchanged().changed());
        assert!(NookVaultSyncResult::from(nook_core::VaultAccessStatus::Ready).changed());
        let epoch = Date::new_0();
        epoch.set_time(0.0);
        assert_eq!(
            IsoTimestamp::try_from(BrowserTimestamp { observed: epoch })?,
            IsoTimestamp::try_from("1970-01-01T00:00:00.000Z".to_owned())?
        );
        assert!(IsoTimestamp::try_from(BrowserTimestamp::now()).is_ok());
        assert!(
            nook_core::VaultRecordView::from([].as_slice())
                .list_join_requests()?
                .is_empty()
        );
        assert!(crate::NookVaultManager::new().pending_joins()?.is_empty());
        assert!(matches!(
            crate::NookVaultManager::new().vault_members(),
            Err(NookError::Precondition(
                nook_core::EnginePrecondition::VaultLocked
            ))
        ));
        Ok(())
    }
}
