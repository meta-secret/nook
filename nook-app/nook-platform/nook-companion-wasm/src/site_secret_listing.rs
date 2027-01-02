//! Typed exports of the Rust-owned "This site" page need and listing.

use crate::WasmValueError;
use nook_companion_core::{
    AuthenticationWorkflowMatch, SitePageNeed, SiteSecretListing, SiteSecretListingRequest,
    SiteSecretVaults,
};
use tsify::{Ts, Tsify};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

/// The page need the content script reports for its classified page.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn site_page_need(
    workflow_match: &Ts<AuthenticationWorkflowMatch>,
) -> Result<SitePageNeed, JsError> {
    workflow_match
        .to_rust()
        .map(SitePageNeed::from)
        .map_err(|_: tsify::Error| WasmValueError::WorkflowMatch.into())
}

/// Presents one keyring:vault section per paired vault, with each vault's
/// matches filtered by the page need, for the side panel.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn present_site_secret_listing(
    page_need: SitePageNeed,
    vaults: &Ts<SiteSecretVaults>,
) -> Result<Ts<SiteSecretListing>, JsError> {
    let vaults = vaults
        .to_rust()
        .map_err(|_: tsify::Error| WasmValueError::VaultMatches)?;
    SiteSecretListingRequest { page_need, vaults }
        .present()
        .into_ts()
        .map_err(|_: tsify::Error| WasmValueError::SecretListing.into())
}

#[cfg(test)]
mod tests {
    #[cfg(target_arch = "wasm32")]
    use super::JsError;
    use crate::WasmValueError;
    use nook_companion_core::{
        SiteSecretItem, SiteSecretListing, SiteSecretListingSummary, SiteSecretMatches,
        SiteSecretRow, SiteSecretSection, SiteSecretSectionContent, SiteSecretVault,
    };
    use tsify::Tsify;

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test::wasm_bindgen_test]
    fn code_challenge_filters_logins_out_of_the_paired_vault() -> Result<(), JsError> {
        use crate::authentication_workflow;
        use nook_companion_core::{
            AuthenticationPageObservation, AuthenticationPageObservations, SitePageNeed,
            SiteSecretKeyring, SiteSecretKind, SiteSecretVaults, StoreId,
        };
        use serde::Deserialize;

        #[derive(Deserialize)]
        struct Panel {
            sections: Vec<VaultSection>,
        }
        #[derive(Deserialize)]
        struct VaultSection {
            vault_store_id: StoreId,
            content: ListedRows,
        }
        #[derive(Deserialize)]
        struct ListedRows {
            rows: Vec<VisibleItem>,
        }
        #[derive(Deserialize)]
        struct VisibleItem {
            kind: SiteSecretKind,
        }

        let page = AuthenticationPageObservations {
            observations: vec![AuthenticationPageObservation {
                one_time_code_field_count: 1.into(),
                ..AuthenticationPageObservation::default()
            }],
        };
        let workflow = authentication_workflow::classify_companion_authentication_workflow(
            &page.into_ts().map_err(WasmValueError::encode)?,
        )?;
        let need = super::site_page_need(&workflow)?;
        assert_eq!(need, SitePageNeed::OneTimeCode);

        let store = StoreId::try_from("store_SMypl8K0w9a".to_owned())?;
        let login = SiteSecretItem {
            kind: SiteSecretKind::Login,
            secret_id: "secret_LoginHome01".to_owned().try_into()?,
            title: "example.test".to_owned().into(),
            account: "alice".to_owned().into(),
            saved_host: "example.test".to_owned().into(),
        };
        let authenticator = SiteSecretItem {
            kind: SiteSecretKind::Authenticator,
            secret_id: "secret_TotpHome001".to_owned().try_into()?,
            ..login.clone()
        };
        let matches = SiteSecretVaults {
            vaults: vec![SiteSecretVault {
                vault_store_id: store.clone(),
                vault_name: "Personal".to_owned().into(),
                keyring: SiteSecretKeyring {
                    device_id: "device-test".to_owned().into(),
                    name: "Home".to_owned().into(),
                },
                matches: SiteSecretMatches {
                    items: vec![login, authenticator],
                },
            }],
        };
        let listing = super::present_site_secret_listing(
            need,
            &matches.into_ts().map_err(WasmValueError::encode)?,
        )?;
        let panel: Panel = serde_wasm_bindgen::from_value(listing.js_value())
            .map_err(WasmValueError::deserialize)?;
        let [vault] = panel.sections.as_slice() else {
            return Err(JsError::new("Expected one paired vault."));
        };
        assert_eq!(vault.vault_store_id, store);
        assert!(matches!(
            vault.content.rows.as_slice(),
            [VisibleItem {
                kind: SiteSecretKind::Authenticator
            }]
        ));
        Ok(())
    }

    #[test]
    fn site_listing_bridge_declares_the_kind_names_and_tagged_unions() {
        assert!(SiteSecretItem::DECL.contains("kind: keyof typeof SiteSecretKind"));
        assert!(SiteSecretItem::DECL.contains("secret_id: SecretId"));
        assert!(SiteSecretMatches::DECL.contains("items: SiteSecretItem[]"));
        assert!(SiteSecretVault::DECL.contains("vault_store_id: StoreId"));
        assert!(SiteSecretVault::DECL.contains("matches: SiteSecretMatches"));
        assert!(SiteSecretListing::DECL.contains("summary: SiteSecretListingSummary"));
        assert!(SiteSecretListing::DECL.contains("sections: SiteSecretSection[]"));
        assert!(SiteSecretListingSummary::DECL.contains(r#"kind: "Listed""#));
        assert!(SiteSecretListingSummary::DECL.contains(r#"kind: "Empty""#));
        assert!(SiteSecretSection::DECL.contains("vault_store_id: StoreId"));
        assert!(SiteSecretSection::DECL.contains("keyring: SiteSecretKeyringName"));
        assert!(SiteSecretSection::DECL.contains("vault: SiteSecretVaultLabel"));
        assert!(SiteSecretSection::DECL.contains("content: SiteSecretSectionContent"));
        assert!(SiteSecretSectionContent::DECL.contains("rows: SiteSecretRow[]"));
        assert!(SiteSecretSectionContent::DECL.contains(r#"kind: "Empty""#));
        assert!(SiteSecretRow::DECL.contains("kind: keyof typeof SiteSecretKind"));
        assert!(SiteSecretRow::DECL.contains("action: SiteSecretAction"));
        assert!(!SiteSecretRow::DECL.contains("vault:"));
    }
}
