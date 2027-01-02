#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Signing material bound to independently protected local keyring entries.
use crate::LocalKeyStoreDbLoadForStore;
use crate::storage::keyring::{KeyringOperationError, KeyringStoreError};
use crate::{NookDatabase, NookError};
use nook_core::{AgeArmoredCiphertext, LocalKeyStoreEntry, WrappedDeviceIdentity};
use nook_core::{
    AppId, AppKey, DeviceSigningPublicKey, KeyringDirectory, KeyringId, SigningIdentity,
    SigningSeedHex,
};
use rexie::TransactionMode;

/// Where a newly protected member's event signer comes from.
#[derive(Clone, Copy)]
pub(crate) enum MemberSigner<'a> {
    /// Use the protected installation signer. Only an eligible new keyring may provision one.
    Installation,
    /// Derived from the protecting passkey beside its app key, so the
    /// passkey re-derives it wherever it re-derives the app key.
    Passkey(&'a SigningSeedHex),
}
/// Resolve the member and its history against one directory snapshot.
pub(super) struct KeyringSigningEvidence<'a> {
    pub(super) directory: &'a KeyringDirectory,
    pub(super) keyring_id: &'a KeyringId,
    pub(super) app_key: &'a AppKey,
}

enum SignerHistory<'a> {
    Unassigned,
    VaultsWithoutKey,
    Established(&'a DeviceSigningPublicKey),
}

pub(super) struct KeyringMemberSigner<'a> {
    keyring_id: &'a KeyringId,
    app_key: &'a AppKey,
    history: SignerHistory<'a>,
}

impl<'a> TryFrom<KeyringSigningEvidence<'a>> for KeyringMemberSigner<'a> {
    type Error = NookError;

    fn try_from(evidence: KeyringSigningEvidence<'a>) -> Result<Self, Self::Error> {
        let keyring = evidence
            .directory
            .keyrings()
            .iter()
            .find(|keyring| keyring.keyring_id == *evidence.keyring_id)
            .ok_or_else(|| {
                NookError::Database("Protected keyring member disappeared".to_owned())
            })?;
        let member = keyring
            .members
            .iter()
            .find(|member| &member.app_id == evidence.app_key.app_id())
            .ok_or_else(|| {
                NookError::Database("Protected keyring member disappeared".to_owned())
            })?;
        let history = match &member.signing_public_key {
            DeviceSigningPublicKey::Unavailable if keyring.vault_deks.is_empty() => {
                SignerHistory::Unassigned
            }
            DeviceSigningPublicKey::Unavailable => SignerHistory::VaultsWithoutKey,
            key @ DeviceSigningPublicKey::Ed25519Hex(_) => SignerHistory::Established(key),
        };
        Ok(Self {
            keyring_id: &keyring.keyring_id,
            app_key: evidence.app_key,
            history,
        })
    }
}

#[derive(Clone, Copy)]
pub(in crate::storage::keyring) struct GenesisOwner<'a> {
    pub(in crate::storage::keyring) keyring_id: &'a KeyringId,
    pub(in crate::storage::keyring) app_key: &'a AppKey,
}

impl KeyringMemberSigner<'_> {
    pub(super) fn open(
        self,
        entry: &LocalKeyStoreEntry,
    ) -> Result<CheckedKeyringSigningMaterial, NookError> {
        if entry.keyring_id() != self.keyring_id {
            return Err(NookError::Database(
                "Protected keyring member disappeared".to_owned(),
            ));
        }
        let seed = entry
            .open_signing_seed(self.app_key)
            .map_err(KeyringOperationError::Membership)?;
        self.verify(seed)
    }

    pub(super) fn provision(
        self,
        signer: MemberSigner<'_>,
    ) -> Result<CheckedKeyringSigningMaterial, NookError> {
        match signer {
            MemberSigner::Passkey(seed) => self.verify(seed.clone()),
            MemberSigner::Installation => match self.history {
                SignerHistory::Unassigned => {
                    let (identity, seed) =
                        SigningIdentity::generate().map_err(KeyringOperationError::Signing)?;
                    Ok(CheckedKeyringSigningMaterial {
                        keyring_id: self.keyring_id.clone(),
                        app_id: self.app_key.app_id().clone(),
                        identity,
                        seed,
                    })
                }
                SignerHistory::Established(_) | SignerHistory::VaultsWithoutKey => {
                    Err(NookError::Database(
                        "Keyring with signing or vault evidence requires its protected signer"
                            .to_owned(),
                    ))
                }
            },
        }
    }

    fn verify(self, seed: SigningSeedHex) -> Result<CheckedKeyringSigningMaterial, NookError> {
        let identity = SigningIdentity::try_from(&seed).map_err(KeyringOperationError::Signing)?;
        if let SignerHistory::Established(expected) = self.history
            && *expected != DeviceSigningPublicKey::from(&identity)
        {
            return Err(NookError::Database(
                "Signing seed does not match the established signing public key".to_owned(),
            ));
        }
        Ok(CheckedKeyringSigningMaterial {
            keyring_id: self.keyring_id.clone(),
            app_id: self.app_key.app_id().clone(),
            identity,
            seed,
        })
    }
}

/// Admission binds the signing operation and the protected seed to one keyring.
///
/// ```compile_fail,E0603
/// use nook_wasm::storage::keyring::local_key_store::signing::CheckedKeyringSigningMaterial;
/// ```
pub(crate) struct CheckedKeyringSigningMaterial {
    keyring_id: KeyringId,
    app_id: AppId,
    seed: SigningSeedHex,
    identity: SigningIdentity,
}

impl CheckedKeyringSigningMaterial {
    pub(super) fn protect(
        self,
        request: nook_auth2::LocalKeyProtectionRequest<'_>,
    ) -> Result<(LocalKeyStoreEntry, DeviceSigningPublicKey), NookError> {
        let entry = request.seal(nook_auth2::KeyringSigningSeed {
            app_id: &self.app_id,
            keyring_id: self.keyring_id,
            seed: &self.seed,
        })?;
        Ok((entry, DeviceSigningPublicKey::from(&self.identity)))
    }

    pub(in crate::storage::keyring) fn seal_for_genesis(
        &self,
        owner: GenesisOwner<'_>,
    ) -> Result<AgeArmoredCiphertext, NookError> {
        if owner.keyring_id != &self.keyring_id || owner.app_key.app_id() != &self.app_id {
            return Err(NookError::Database(
                "Genesis event belongs to another signer.".to_owned(),
            ));
        }
        self.seed
            .seal_for(owner.app_key)
            .map_err(KeyringOperationError::Membership)
            .map_err(NookError::from)
    }

    pub(crate) fn identity(&self) -> &SigningIdentity {
        &self.identity
    }
}

impl From<CheckedKeyringSigningMaterial> for SigningIdentity {
    fn from(material: CheckedKeyringSigningMaterial) -> Self {
        material.identity
    }
}

pub(crate) struct LocalKeyringSigner<'a> {
    pub(crate) app_key: &'a AppKey,
}
enum ProtectedEntryCheck<'a> {
    Session,
    Unlocked(&'a WrappedDeviceIdentity),
}
impl LocalKeyringSigner<'_> {
    pub(crate) async fn load_protected(self) -> Result<CheckedKeyringSigningMaterial, NookError> {
        self.load(ProtectedEntryCheck::Session).await
    }
    pub(crate) async fn load_after_unlock(
        self,
        expected: &WrappedDeviceIdentity,
    ) -> Result<DeviceSigningPublicKey, NookError> {
        Ok(self
            .load(ProtectedEntryCheck::Unlocked(expected))
            .await?
            .identity()
            .into())
    }
    async fn load(
        self,
        check: ProtectedEntryCheck<'_>,
    ) -> Result<CheckedKeyringSigningMaterial, NookError> {
        let app_key = self.app_key;
        let rexie = NookDatabase::open_nook_database().await?;
        let transaction = rexie
            .transaction(&["vault"], TransactionMode::ReadOnly)
            .map_err(|error| KeyringStoreError::SigningLoad(error.into()))?;
        let store = transaction
            .store("vault")
            .map_err(|error| KeyringStoreError::SigningStore(error.into()))?;
        let directory = NookDatabase::load_directory_for_write(&store).await?;
        let key_store = NookDatabase::load_local_key_store_for_store(LocalKeyStoreDbLoadForStore {
            store: &store,
            directory: &directory,
        })
        .await?;
        let existing = key_store
            .entries()
            .iter()
            .find(|entry| entry.app_id() == app_key.app_id())
            .ok_or_else(|| {
                NookError::Database("App key has no protected local keyring entry".to_owned())
            })?;
        if let ProtectedEntryCheck::Unlocked(expected) = check
            && expected != &existing.wrapped_app_key()
        {
            return Err(NookError::Database(
                "Protected keyring changed during unlock".to_owned(),
            ));
        }
        let signing = KeyringMemberSigner::try_from(KeyringSigningEvidence {
            directory: &directory,
            keyring_id: existing.keyring_id(),
            app_key,
        })?
        .open(existing)?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| KeyringStoreError::SigningCompletion(error.into()))?;
        Ok(signing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn checked_signer_rejects_protection_by_another_app() -> Result<(), NookError> {
        let owner = AppKey::generate();
        let other = AppKey::generate();
        let signer = KeyringMemberSigner {
            keyring_id: &KeyringId::generate()?,
            app_key: &owner,
            history: SignerHistory::Unassigned,
        }
        .provision(MemberSigner::Installation)?;
        let request = other.prepare_local_protection(NookDatabase::passkey_fixture(&other)?)?;
        assert!(matches!(
            signer.protect(request),
            Err(NookError::MultiDevice(
                nook_core::MultiDeviceError::InvalidDeviceIdentity(
                    nook_auth2::DeviceIdentityFailure::AppIdMismatch
                )
            ))
        ));
        Ok(())
    }

    #[test]
    fn directory_binding_errors_do_not_disclose_keyring_ids() -> anyhow::Result<()> {
        use super::super::LocalKeyStoreDbValidateDirectoryBinding;
        use nook_core::{
            EngineFailure, EnginePrecondition, KeyringCreation, LocalKeyStore, MemberLabelState,
            MultiDeviceError, NookFailure,
        };

        let member = AppKey::generate();
        let created = KeyringDirectory::empty()
            .create_keyring(KeyringCreation {
                label: "Personal",
                app_key: &member,
                member_label: MemberLabelState::Unnamed,
            })
            .map_err(MultiDeviceError::from)?;
        let other = AppKey::generate();
        let signer = KeyringMemberSigner {
            keyring_id: &created.keyring_id,
            app_key: &other,
            history: SignerHistory::Unassigned,
        }
        .provision(MemberSigner::Installation)?;
        let request = other.prepare_local_protection(NookDatabase::passkey_fixture(&other)?)?;
        let (entry, _) = signer.protect(request)?;
        let key_store = LocalKeyStore::empty()
            .insert(entry)
            .map_err(MultiDeviceError::from)?;

        for (directory, expected) in [
            (
                KeyringDirectory::empty(),
                "Database error: Local key store entry is absent from the directory.",
            ),
            (
                created.directory,
                "Database error: Local keyring app id is not a member of the keyring.",
            ),
        ] {
            let Err(error) = NookDatabase::validate_key_store_directory_binding(
                LocalKeyStoreDbValidateDirectoryBinding {
                    key_store: &key_store,
                    directory: &directory,
                },
            ) else {
                anyhow::bail!("invalid directory binding was accepted");
            };
            assert_eq!(error.to_string(), expected);
            assert!(!format!("{error:?}").contains("idn_"));
            assert_eq!(
                NookFailure::from(&error),
                NookFailure::Engine(EngineFailure::Precondition(
                    EnginePrecondition::StateInvariant
                ))
            );
        }
        Ok(())
    }

    #[test]
    fn existing_keyring_cannot_replace_a_missing_protected_signer() -> Result<(), NookError> {
        let keyring_id = KeyringId::generate()?;
        let app_key = AppKey::generate();
        let (signer, _) = SigningIdentity::generate()?;
        let established = DeviceSigningPublicKey::from(&signer);
        for history in [
            SignerHistory::Established(&established),
            SignerHistory::VaultsWithoutKey,
        ] {
            let result = KeyringMemberSigner {
                keyring_id: &keyring_id,
                app_key: &app_key,
                history,
            }
            .provision(MemberSigner::Installation);
            assert!(matches!(result, Err(NookError::Database(_))));
        }
        Ok(())
    }
}
