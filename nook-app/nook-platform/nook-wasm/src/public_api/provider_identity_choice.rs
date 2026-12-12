//! What the user can decide about each identity a provider holds.
//!
//! Rust groups the listed vaults by identity, decides each identity's
//! standing from the listing and the checks run on the page, and names the
//! decisions it allows. The setup and recovery screens only render them.
use crate::{TypedInput, TypedOutput};
use nook_core::{
    CredentialCheckReport, IdentitySession, ProviderIdentityChoice, ProviderIdentityChoices,
    ProviderListedIdentity, ProviderVaultSummary,
};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

/// A listing, the checks run on its page, and whether an identity is in use.
#[derive(Debug, Clone, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookProviderIdentityChoicesRequest {
    pub vaults: Vec<ProviderVaultSummary>,
    /// The listing's `identities`: every identity the provider holds, a
    /// vaultless one included.
    pub identities: Vec<ProviderListedIdentity>,
    pub checks: Vec<CredentialCheckReport>,
    pub session: IdentitySession,
}

/// Every listed identity with its standing, decisions, and vaults.
#[derive(Debug, Clone, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct NookProviderIdentityChoices {
    pub identities: Vec<ProviderIdentityChoice>,
}

/// Group a provider listing by identity and say what each one allows.
#[wasm_bindgen]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn provider_identity_choices(
    request: &tsify::Ts<NookProviderIdentityChoicesRequest>,
) -> Result<tsify::Ts<NookProviderIdentityChoices>, crate::NookRejection> {
    let request = request.decode()?;
    let choices = NookProviderIdentityChoices {
        identities: ProviderIdentityChoices {
            vaults: &request.vaults,
            identities: &request.identities,
            checks: &request.checks,
            session: request.session,
        }
        .choices(),
    };
    Ok(choices.encode()?)
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use nook_core::{
        CreationOrigin, FilingIdentity, IdentityId, IdentityWords, ProviderIdentityJoin,
        ProviderIdentityLog, ProviderKeyringDetails, ProviderKeyringDevices, ProviderKeyringVault,
        ProviderLogCount, ProviderSiteHint, ProviderVaultName, ProviderVaultTime, StoreId,
    };
    use serde_json::Value;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    fn an_empty_listing_has_no_identity_to_decide_in_either_session() -> anyhow::Result<()> {
        for session in [IdentitySession::IdentityInUse, IdentitySession::NoIdentity] {
            let request = NookProviderIdentityChoicesRequest {
                vaults: Vec::new(),
                identities: Vec::new(),
                checks: Vec::new(),
                session,
            }
            .encode()?;
            let choices = provider_identity_choices(&request)
                .map_err(|error| anyhow::anyhow!("{error:?}"))?
                .decode()?;
            assert!(choices.identities.is_empty());
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    fn locked_site_and_registry_without_member_ids_cross_the_wasm_boundary() -> anyhow::Result<()> {
        let identity_id = IdentityId::parse("idn_exampleabcd")?;
        let details = ProviderKeyringDetails {
            devices: ProviderKeyringDevices::Locked,
            created_at: ProviderVaultTime::Unreported,
            site: ProviderSiteHint::Recorded {
                origin: CreationOrigin::try_from("http://localhost:4173".to_owned())?,
            },
            vaults: vec![ProviderKeyringVault {
                store_id: StoreId::parse("store_vaultabcd01")?,
                name: ProviderVaultName::Unknown,
                site: ProviderSiteHint::Unrecorded,
            }],
        };
        let request = NookProviderIdentityChoicesRequest {
            vaults: Vec::new(),
            identities: vec![ProviderListedIdentity {
                identity: FilingIdentity {
                    words: IdentityWords::of(&identity_id),
                    identity_id,
                    short_id: "examplea".to_owned(),
                    name: ProviderVaultName::Unknown,
                    log: ProviderIdentityLog::Read {
                        devices: ProviderLogCount::from(1),
                        newest_device: ProviderVaultTime::Unreported,
                        vaults: ProviderLogCount::from(1),
                        recovery_passphrases: ProviderLogCount::from(0),
                        this_browser: false,
                        join: ProviderIdentityJoin::NotAsked,
                    },
                },
                details: details.clone(),
            }],
            checks: Vec::new(),
            session: IdentitySession::NoIdentity,
        }
        .encode()?;
        let choices = provider_identity_choices(&request)
            .map_err(|error| anyhow::anyhow!("{error:?}"))?
            .decode()?;
        let [choice] = choices.identities.as_slice() else {
            anyhow::bail!("one named keyring is listed");
        };
        assert_eq!(choice.details, details);
        let wire = serde_json::to_value(choice)?;
        assert_eq!(
            wire.pointer("/passkey_check").and_then(Value::as_str),
            Some("Available")
        );
        assert_eq!(
            wire.pointer("/details/devices/state")
                .and_then(Value::as_str),
            Some("Locked")
        );
        assert!(wire.pointer("/details/devices/devices").is_none());
        assert!(wire.pointer("/details/devices/creator").is_none());
        assert_eq!(
            wire.pointer("/details/vaults/0/store_id")
                .and_then(Value::as_str),
            Some("store_vaultabcd01")
        );
        Ok(())
    }
}
