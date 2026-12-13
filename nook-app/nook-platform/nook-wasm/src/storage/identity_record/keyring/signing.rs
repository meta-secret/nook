#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Signing material bound to independently protected local identity entries.
use crate::KeyringDbLoadKeyringForStore;
use crate::{NookDatabase, NookError};
use nook_core::{
    AppId, AppKey, DeviceSigningPublicKey, IdentityDirectory, IdentityId, SigningIdentity,
    SigningSeedHex,
};
use nook_core::{LocalIdentityProtection, WrappedDeviceIdentity};
use rexie::TransactionMode;
use zeroize::Zeroizing;

/// Where a newly protected member's event signer comes from.
#[derive(Clone, Copy)]
pub(crate) enum MemberSigner<'a> {
    /// Use the protected installation signer. Only an eligible new identity may provision one.
    Installation,
    /// Derived from the protecting passkey beside its app key, so the
    /// passkey re-derives it wherever it re-derives the app key.
    Passkey(&'a SigningSeedHex),
}
/// Where an unprotected identity's signing seed comes from.
pub(super) enum SigningSeedOrigin<'a> {
    /// Provision only an installation with no prior signing or vault evidence.
    ExistingInstallation,
    NewIdentity,
    /// The protecting passkey's derived signer.
    Passkey(&'a SigningSeedHex),
}
pub(super) enum IdentityVaultEvidence {
    Empty,
    Established,
}
pub(super) struct IdentitySigningEvidence<'a> {
    pub(super) directory: &'a IdentityDirectory,
    pub(super) identity_id: &'a IdentityId,
    pub(super) app_id: &'a AppId,
}
pub(super) struct IdentitySigningSource<'a> {
    pub(super) existing: LocalIdentityProtection<'a>,
    pub(super) app_key: &'a AppKey,
    pub(super) origin: SigningSeedOrigin<'a>,
    pub(super) established: &'a DeviceSigningPublicKey,
    pub(super) vaults: IdentityVaultEvidence,
}
/// A seed and its checked public key stay together until the owner consumes them.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::identity_record::keyring::signing::CheckedIdentitySigningMaterial;
/// ```
pub(super) struct CheckedIdentitySigningMaterial {
    seed: Zeroizing<String>,
    public_key: DeviceSigningPublicKey,
}
impl CheckedIdentitySigningMaterial {
    #[must_use]
    pub(super) fn seed(&self) -> &str {
        &self.seed
    }
    #[must_use]
    pub(super) fn public_key(&self) -> &DeviceSigningPublicKey {
        &self.public_key
    }
    #[must_use]
    pub(super) fn into_seed(self) -> Zeroizing<String> {
        self.seed
    }
}
struct EstablishedSigningKey<'a>(&'a DeviceSigningPublicKey);
impl EstablishedSigningKey<'_> {
    fn check(&self, derived: &DeviceSigningPublicKey) -> Result<(), NookError> {
        if !matches!(self.0, DeviceSigningPublicKey::Unavailable) && self.0 != derived {
            return Err(NookError::Database(
                "Signing seed does not match the established signing public key".to_owned(),
            ));
        }
        Ok(())
    }
}
impl IdentitySigningSource<'_> {
    pub(super) fn check(self) -> Result<CheckedIdentitySigningMaterial, NookError> {
        let existing = self.existing;
        let app_key = self.app_key;
        let established = self.established;
        let seed = Zeroizing::new(match existing {
            LocalIdentityProtection::Protected(entry) => entry
                .open_signing_seed(app_key)
                .map_err(|error| NookError::Database(error.to_string()))?
                .into_inner(),
            LocalIdentityProtection::Unprotected => match self.origin {
                SigningSeedOrigin::Passkey(seed) => seed.as_str().to_owned(),
                SigningSeedOrigin::ExistingInstallation => {
                    if !matches!(established, DeviceSigningPublicKey::Unavailable)
                        || matches!(self.vaults, IdentityVaultEvidence::Established)
                    {
                        return Err(NookError::Database(
                            "Identity with signing or vault evidence requires its protected signer"
                                .to_owned(),
                        ));
                    }
                    SigningIdentity::generate()
                        .map_err(|error| NookError::Database(error.to_string()))?
                        .1
                        .into_inner()
                }
                SigningSeedOrigin::NewIdentity => SigningIdentity::generate()
                    .map_err(|error| NookError::Database(error.to_string()))?
                    .1
                    .into_inner(),
            },
        });
        let signing = SigningIdentity::from_seed_hex_stored(&seed)
            .map_err(|error| NookError::Database(error.to_string()))?;
        let signing_public_key = signing.public_key();
        EstablishedSigningKey(self.established).check(&signing_public_key)?;
        Ok(CheckedIdentitySigningMaterial {
            seed,
            public_key: signing_public_key,
        })
    }
}
impl IdentitySigningEvidence<'_> {
    pub(super) fn public_key(&self) -> Result<DeviceSigningPublicKey, NookError> {
        self.directory
            .identities()
            .iter()
            .find(|identity| identity.identity_id == *self.identity_id)
            .and_then(|identity| {
                identity
                    .members
                    .iter()
                    .find(|member| member.app_id == *self.app_id)
            })
            .map(|member| member.signing_public_key.clone())
            .ok_or_else(|| NookError::Database("Protected identity member disappeared".to_owned()))
    }
    pub(super) fn vaults(&self) -> Result<IdentityVaultEvidence, NookError> {
        self.directory
            .identities()
            .iter()
            .find(|identity| identity.identity_id == *self.identity_id)
            .map(|identity| {
                if identity.vault_deks.is_empty() {
                    IdentityVaultEvidence::Empty
                } else {
                    IdentityVaultEvidence::Established
                }
            })
            .ok_or_else(|| NookError::Database("Protected identity disappeared".to_owned()))
    }
}
pub(crate) struct LocalIdentitySigner<'a> {
    pub(crate) app_key: &'a AppKey,
}
enum ProtectedEntryCheck<'a> {
    Session,
    Unlocked(&'a WrappedDeviceIdentity),
}
impl LocalIdentitySigner<'_> {
    pub(crate) async fn load_protected(self) -> Result<Zeroizing<String>, NookError> {
        Ok(self.load(ProtectedEntryCheck::Session).await?.into_seed())
    }
    pub(crate) async fn load_after_unlock(
        self,
        expected: &WrappedDeviceIdentity,
    ) -> Result<DeviceSigningPublicKey, NookError> {
        Ok(self
            .load(ProtectedEntryCheck::Unlocked(expected))
            .await?
            .public_key)
    }
    async fn load(
        self,
        check: ProtectedEntryCheck<'_>,
    ) -> Result<CheckedIdentitySigningMaterial, NookError> {
        let app_key = self.app_key;
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadOnly)
            .map_err(|error| {
                NookError::IndexedDb(format!("Identity signing key load error: {error:?}"))
            })?;
        let store = transaction.store("vault").map_err(|error| {
            NookError::IndexedDb(format!("Identity signing key store error: {error:?}"))
        })?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let keyring = NookDatabase::load_keyring_for_store(KeyringDbLoadKeyringForStore {
            store: &store,
            directory: &directory,
        })
        .await?;
        let existing = keyring
            .entries()
            .iter()
            .find(|entry| entry.app_id() == app_key.app_id())
            .ok_or_else(|| {
                NookError::Database("App key has no protected local keyring entry".to_owned())
            })?;
        if let ProtectedEntryCheck::Unlocked(expected) = check
            && expected != existing.wrapped_app_key()
        {
            return Err(NookError::Database(
                "Protected identity changed during unlock".to_owned(),
            ));
        }
        let identity_id = existing.identity_id().clone();
        let evidence = IdentitySigningEvidence {
            directory: &directory,
            identity_id: &identity_id,
            app_id: app_key.app_id(),
        };
        let established = evidence.public_key()?;
        let vaults = evidence.vaults()?;
        let signing = IdentitySigningSource {
            existing: LocalIdentityProtection::Protected(existing),
            app_key,
            origin: SigningSeedOrigin::ExistingInstallation,
            established: &established,
            vaults,
        }
        .check()?;
        transaction.done().await.map_err(|error| {
            NookError::IndexedDb(format!("Identity signing key completion error: {error:?}"))
        })?;
        Ok(signing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_identity_cannot_replace_a_missing_protected_signer() -> Result<(), NookError> {
        let app_key = AppKey::generate().map_err(NookDatabase::map_domain_error)?;
        let (signer, _) = SigningIdentity::generate()?;
        for (established, vaults) in [
            (signer.public_key(), IdentityVaultEvidence::Empty),
            (
                DeviceSigningPublicKey::Unavailable,
                IdentityVaultEvidence::Established,
            ),
        ] {
            let result = IdentitySigningSource {
                existing: LocalIdentityProtection::Unprotected,
                app_key: &app_key,
                origin: SigningSeedOrigin::ExistingInstallation,
                established: &established,
                vaults,
            }
            .check();
            assert!(matches!(result, Err(NookError::Database(_))));
        }
        Ok(())
    }
}
