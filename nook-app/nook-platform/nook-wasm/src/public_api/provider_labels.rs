use crate::{TypedInput, TypedOutput};
use nook_core::{ProviderSetupHeading, StorageMode};
use nook_i18n::CatalogMessage;
use nook_i18n::keys::ToastsKey;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[must_use]
#[rustfmt::skip] #[cfg_attr(dylint_lib = "nook_domain_api", expect(unowned_function, reason = "FFI boundary: wasm-bindgen export"))] pub fn default_github_repo() -> String {
    nook_core::DEFAULT_GITHUB_REPO_NAME.to_owned()
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn wasm_storage_mode_for_provider(
    kind: &tsify::Ts<nook_core::ProviderKind>,
) -> Result<String, crate::NookRejection> {
    let kind = kind.decode()?;
    Ok(match StorageMode::from(kind) {
        StorageMode::Local => "local",
        StorageMode::Github => "github",
        StorageMode::GoogleDrive => "google-drive",
        StorageMode::ICloud => "icloud",
        StorageMode::S3 => "s3",
    }
    .to_owned())
}

/// The label a row of `kind` takes from a detail: a folder name, a
/// repository, or an S3 location.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_default_label(
    kind: &tsify::Ts<nook_core::ProviderKind>,
    detail: &str,
) -> Result<String, crate::NookRejection> {
    let kind = kind.decode()?;
    Ok(kind.label_with_detail(detail))
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_default_label_without_detail(
    kind: &tsify::Ts<nook_core::ProviderKind>,
) -> Result<String, crate::NookRejection> {
    let kind = kind.decode()?;
    Ok(kind.bare_label())
}

/// The toast a successful connect through a provider of `kind` shows.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_connected_toast_key(
    kind: &tsify::Ts<nook_core::ProviderKind>,
) -> Result<tsify::Ts<CatalogMessage>, crate::NookRejection> {
    let kind = kind.decode()?;
    Ok(CatalogMessage::from(ToastsKey::from(kind)).encode()?)
}

/// Setup headings use catalog messages except for the host's own browser key.
#[derive(serde::Serialize, tsify::Tsify)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq, serde::Deserialize))]
#[serde(transparent)]
#[tsify(type = "string")]
pub struct ProviderSetupTitle(Heading);

#[derive(serde::Serialize)]
#[cfg_attr(test, derive(Debug, PartialEq, Eq, serde::Deserialize))]
#[serde(untagged)]
enum Heading {
    Catalog(CatalogMessage),
    ThisBrowser(String),
}

impl From<nook_core::ProviderSetupNameRequest> for ProviderSetupTitle {
    fn from(request: nook_core::ProviderSetupNameRequest) -> Self {
        Self(match ProviderSetupHeading::from(request.kind) {
            ProviderSetupHeading::ThisBrowser => Heading::ThisBrowser(request.this_browser_key),
            ProviderSetupHeading::Storage(key) => Heading::Catalog(CatalogMessage::from(key)),
            ProviderSetupHeading::Picker(key) => Heading::Catalog(CatalogMessage::from(key)),
        })
    }
}

/// The translation key the host displays above provider setup.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn provider_setup_name_key(
    request: &tsify::Ts<nook_core::ProviderSetupNameRequest>,
) -> Result<tsify::Ts<ProviderSetupTitle>, crate::NookRejection> {
    Ok(ProviderSetupTitle::from(request.decode()?).encode()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{OAuthFilePreset, ProviderKind, ProviderSetupNameRequest};
    use nook_i18n::keys;
    use tsify::Tsify;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn provider_label_exports_cover_modes_and_details() -> Result<(), crate::NookRejection> {
        assert_eq!(default_github_repo(), "nook");
        let drive = Tsify::into_ts(&ProviderKind::OauthFile(OAuthFilePreset::GoogleDrive))?;
        assert_eq!(wasm_storage_mode_for_provider(&drive)?, "google-drive");
        let icloud = Tsify::into_ts(&ProviderKind::OauthFile(OAuthFilePreset::ICloud))?;
        assert_eq!(wasm_storage_mode_for_provider(&icloud)?, "icloud");
        assert_eq!(provider_default_label(&icloud, "ignored")?, "iCloud");
        let folder = Tsify::into_ts(&ProviderKind::LocalFolder)?;
        assert_eq!(
            provider_default_label(&folder, " backups ")?,
            "Local backup · backups"
        );
        assert_eq!(
            provider_default_label_without_detail(&folder)?,
            "Local backup"
        );
        let github = Tsify::into_ts(&ProviderKind::Github)?;
        assert_eq!(wasm_storage_mode_for_provider(&github)?, "github");
        assert_eq!(provider_default_label(&github, " repo ")?, "GitHub · repo");
        Ok(())
    }

    #[wasm_bindgen_test]
    fn the_connect_toast_and_setup_name_come_from_the_kind() -> Result<(), crate::NookRejection> {
        let icloud = Tsify::into_ts(&ProviderKind::OauthFile(OAuthFilePreset::ICloud))?;
        assert_eq!(
            provider_connected_toast_key(&icloud)?.decode()?,
            CatalogMessage::from(ToastsKey::GoogleDriveConnected)
        );
        let name = |kind| {
            Tsify::into_ts(&ProviderSetupNameRequest {
                kind,
                this_browser_key: "host.this_browser".to_owned(),
            })
        };
        assert_eq!(
            provider_setup_name_key(&name(ProviderKind::OauthFile(OAuthFilePreset::ICloud))?)?
                .decode()?,
            ProviderSetupTitle(Heading::Catalog(CatalogMessage::from(
                keys::ProviderPickerKey::Icloud
            )))
        );
        assert_eq!(
            provider_setup_name_key(&name(ProviderKind::Local)?)?.decode()?,
            ProviderSetupTitle(Heading::ThisBrowser("host.this_browser".to_owned()))
        );
        Ok(())
    }
}
