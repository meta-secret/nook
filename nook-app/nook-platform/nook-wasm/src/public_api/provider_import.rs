use crate::{TypedInput, TypedOutput};
use nook_core::{AdmittedProviderRow, ProviderCredentialAdmissionError, StorageProvider};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use wasm_bindgen::prelude::wasm_bindgen;

/// Unknown Chrome pairing value decoded through the canonical provider schema.
#[derive(Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "unknown")]
pub struct ExtensionPairingStorageProviderAdmission(StorageProvider);

/// Generated provider payload returned to Web after Rust admission.
#[derive(Serialize, Tsify)]
#[serde(transparent)]
pub struct ExtensionPairingStorageProviderPayload(
    #[tsify(type = "StorageProvider")] AdmittedProviderRow,
);

impl TryFrom<ExtensionPairingStorageProviderAdmission> for ExtensionPairingStorageProviderPayload {
    type Error = ProviderCredentialAdmissionError;

    fn try_from(admission: ExtensionPairingStorageProviderAdmission) -> Result<Self, Self::Error> {
        let ExtensionPairingStorageProviderAdmission(row) = admission;
        AdmittedProviderRow::try_from(row).map(Self)
    }
}

/// Decode one extension-pairing provider and reject plaintext credentials.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_extension_pairing_storage_provider(
    admission: &tsify::Ts<ExtensionPairingStorageProviderAdmission>,
) -> Result<tsify::Ts<ExtensionPairingStorageProviderPayload>, crate::NookRejection> {
    Ok(ExtensionPairingStorageProviderPayload::try_from(admission.decode()?)?.encode()?)
}

/// Decode external provider snapshots through the Rust-owned serde contract.
///
/// `Tsify` performs the JavaScript-to-Rust conversion before this function
/// runs. Invalid nested variants fail at that boundary.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn decode_storage_providers(
    snapshot: &tsify::Ts<nook_core::AuthProvidersSnapshot>,
) -> Result<tsify::Ts<nook_core::AuthProvidersSnapshot>, crate::NookRejection> {
    Ok(snapshot.decode()?.encode()?)
}

#[cfg(all(test, target_arch = "wasm32"))]
mod wasm_tests {
    use super::*;
    use crate::NookError;
    use js_sys::JSON;
    use tsify::Ts;
    use wasm_bindgen_test::wasm_bindgen_test;

    const FLAT_PROVIDER_SNAPSHOT: &str = r#"{
        "providers": [{
            "id": "github",
            "type": "github",
            "label": "GitHub",
            "githubPat": { "state": "token", "value": "github_pat_fixture" },
            "githubRepo": { "state": "repository", "value": "owner/repo" },
            "oauthFile": { "state": "notApplicable" },
            "localFolder": { "state": "notApplicable" },
            "s3": { "state": "notApplicable" },
            "storeId": { "state": "unscoped" },
            "createdAt": "2026-08-08T00:00:00.000Z"
        }],
        "activeVaultStoreId": { "state": "unselected" }
    }"#;

    /// A current-shape snapshot; `checkpoint` is spliced in before the
    /// creation time.
    fn nested_provider_snapshot(checkpoint: &str) -> String {
        format!(
            r#"{{"providers":[{{"id":"github","label":"GitHub","storeId":{{"state":"unscoped"}},{checkpoint}"createdAt":"2026-08-08T00:00:00.000Z","provider":{{"type":"github","repository":{{"state":"repository","value":"repo"}},"token":"github_pat_fixture"}}}}],"activeVaultStoreId":{{"state":"unselected"}}}}"#
        )
    }

    const MALFORMED_PROVIDER_SNAPSHOT: &str = r#"{
        "providers": [{
            "id": "github",
            "type": "github",
            "label": "GitHub",
            "githubPat": { "state": "token" },
            "githubRepo": { "state": "repository", "value": "owner/repo" },
            "oauthFile": { "state": "notApplicable" },
            "localFolder": { "state": "notApplicable" },
            "s3": { "state": "notApplicable" },
            "storeId": { "state": "unscoped" },
            "createdAt": "2026-08-08T00:00:00.000Z"
        }],
        "activeVaultStoreId": { "state": "unselected" }
    }"#;

    fn decode_snapshot_json(
        input: &str,
    ) -> Result<tsify::Ts<nook_core::AuthProvidersSnapshot>, crate::NookError> {
        let value =
            JSON::parse(input).map_err(|_| NookError::invariant("provider fixture must parse"))?;
        // Preserve the actual JavaScript fixture for the typed owning export.
        Ok(Ts::new_unchecked(value))
    }

    #[wasm_bindgen_test]
    fn provider_decoder_rejects_the_flat_shape_and_a_missing_checkpoint()
    -> Result<(), crate::NookError> {
        // No snapshot is migrated: the old flat row and a row without its
        // sync checkpoint both fail, and only the complete row decodes.
        assert!(decode_storage_providers(&decode_snapshot_json(FLAT_PROVIDER_SNAPSHOT)?).is_err());
        assert!(
            decode_storage_providers(&decode_snapshot_json(&nested_provider_snapshot(""))?)
                .is_err()
        );
        assert!(
            decode_storage_providers(&decode_snapshot_json(MALFORMED_PROVIDER_SNAPSHOT)?).is_err()
        );
        let complete = nested_provider_snapshot(r#""syncCheckpoint":{"state":"neverSynced"},"#);
        assert!(decode_storage_providers(&decode_snapshot_json(&complete)?).is_ok());
        Ok(())
    }
}

#[cfg(test)]
mod extension_pairing_provider_tests {
    use super::*;
    use crate::NookError;
    use anyhow::Context;
    use nook_core::{
        AppKey, GithubProvider, ProviderSecretText, ProviderVaultScope, StoredGithubRepository,
        StoredProvider,
    };
    use nook_core::{EngineFailure, EnginePrecondition, NookFailure};
    use serde_json::Value;
    use std::error::Error;

    const MARKER_ONLY: &str = "-----BEGIN AGE ENCRYPTED FILE-----\nfixture";

    struct ProviderFixture;

    impl ProviderFixture {
        fn json(token: &str) -> String {
            let token = Value::String(token.to_owned());
            format!(
                r#"{{"id":"github","label":"GitHub","storeId":{{"state":"unscoped"}},"syncCheckpoint":{{"state":"neverSynced"}},"createdAt":"2026-08-08T00:00:00.000Z","provider":{{"type":"github","repository":{{"state":"repository","value":"repo"}},"token":{token}}}}}"#
            )
        }
    }

    #[test]
    fn pairing_provider_admission_is_unknown_and_returns_generated_payload() -> anyhow::Result<()> {
        assert!(ExtensionPairingStorageProviderAdmission::DECL.ends_with(" = unknown;"));
        assert!(ExtensionPairingStorageProviderPayload::DECL.ends_with(" = StorageProvider;"));
        let identity = AppKey::generate();
        let sealed = identity.seal_utf8("fixture")?;
        let row = StorageProvider::never_synced(
            "github".to_owned(),
            ProviderVaultScope::Unscoped,
            "2026-08-08T00:00:00.000Z".to_owned(),
            StoredProvider::Github(GithubProvider {
                repository: StoredGithubRepository::Repository("repo".to_owned()),
                token: ProviderSecretText::try_from(sealed)?,
            }),
        );
        let admission = serde_json::from_value::<ExtensionPairingStorageProviderAdmission>(
            serde_json::to_value(&row)?,
        )?;
        let payload = ExtensionPairingStorageProviderPayload::try_from(admission)?;
        let admitted: StorageProvider = serde_json::from_value(serde_json::to_value(payload)?)?;
        assert_eq!(admitted, row);
        Ok(())
    }

    #[test]
    fn pairing_provider_admission_rejects_unknown_missing_and_wrong_fields() {
        for damaged in [
            ProviderFixture::json(MARKER_ONLY)
                .replace("\"createdAt\"", "\"futureField\":true,\"createdAt\""),
            ProviderFixture::json(MARKER_ONLY).replace("\"label\":\"GitHub\",", ""),
            ProviderFixture::json(MARKER_ONLY).replace("\"label\":\"GitHub\"", "\"label\":false"),
        ] {
            assert!(
                serde_json::from_str::<ExtensionPairingStorageProviderAdmission>(&damaged).is_err()
            );
        }
    }

    #[test]
    fn pairing_provider_decoder_rejects_plaintext() -> anyhow::Result<()> {
        for token in ["plaintext-token", MARKER_ONLY] {
            let admission = serde_json::from_str::<ExtensionPairingStorageProviderAdmission>(
                &ProviderFixture::json(token),
            )?;
            let Err(failure) = ExtensionPairingStorageProviderPayload::try_from(admission) else {
                anyhow::bail!("an unencrypted credential was admitted");
            };
            let error = NookError::from(failure);
            let source = error.source().context("missing admission failure")?;
            assert!(matches!(
                source.downcast_ref::<ProviderCredentialAdmissionError>(),
                Some(ProviderCredentialAdmissionError::Unencrypted(_))
            ));
            assert!(source.source().is_some());
            assert!(!format!("{error:?} {error}").contains(token));
            assert_eq!(
                NookFailure::from(&error),
                NookFailure::Engine(EngineFailure::Precondition(
                    EnginePrecondition::ProviderCredentialUnencrypted
                ))
            );
        }
        Ok(())
    }
}
