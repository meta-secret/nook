//! The popup seals source credentials directly to the paired vault's device.
//! The offscreen manager consumes them without exporting plaintext to JavaScript.
use super::{
    NookBitwardenCloudFailure, NookBitwardenCloudImport, NookBitwardenCloudRegion,
    NookBitwardenImportDestination, NookImportResult, NookVaultManager,
};
use crate::ExtensionPairingDatabase;
use nook_companion_core::BitwardenImportGrant;
use nook_core::{AgeArmoredCiphertext, DeviceIdentity, StoreId};
use serde::{Deserialize, Serialize};
use std::mem;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};
use web_sys::AbortSignal;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

const MAX_ARMORED_BYTES: usize = 128 * 1024;
const MAX_INPUT_BYTES: usize = 4096;
const DELIVERY_WINDOW_MS: f64 = 60_000.0;

#[derive(Serialize, Deserialize, Zeroize, ZeroizeOnDrop)]
#[serde(transparent)]
struct CredentialText(String);

impl CredentialText {
    fn take(&mut self) -> String {
        mem::take(&mut self.0)
    }

    fn admitted(&self) -> bool {
        !self.0.is_empty() && self.0.len() <= MAX_INPUT_BYTES
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ProviderCredentials {
    email: CredentialText,
    client_id: CredentialText,
    client_secret: CredentialText,
    master_password: CredentialText,
}

impl ProviderCredentials {
    fn admitted(&self) -> bool {
        self.email.admitted()
            && self.client_id.admitted()
            && self.client_secret.admitted()
            && self.master_password.admitted()
    }
}

/// A domain tag prevents ciphertext for another operation acquiring import semantics.
#[derive(Serialize, Deserialize)]
#[serde(tag = "purpose", deny_unknown_fields)]
enum ImportConsent {
    BitwardenCloudImport {
        destination: BitwardenImportGrant,
        region: NookBitwardenCloudRegion,
        issued_at_ms: f64,
        credentials: ProviderCredentials,
    },
}

impl ImportConsent {
    fn seal(self) -> Result<String, JsError> {
        let Self::BitwardenCloudImport {
            destination,
            credentials,
            ..
        } = &self;
        if !credentials.admitted() {
            return Err(NookBitwardenCloudFailure::failure());
        }
        let plaintext = Zeroizing::new(
            serde_json::to_vec(&self).map_err(|_| NookBitwardenCloudFailure::failure())?,
        );
        destination
            .device_public_key
            .seal_bytes(&plaintext)
            .map(AgeArmoredCiphertext::into_inner)
            .map_err(|_| NookBitwardenCloudFailure::failure())
    }

    fn open(
        sealed: &str,
        recipient: &DeviceIdentity,
        destination: &BitwardenImportGrant,
        now_ms: f64,
    ) -> Result<(NookBitwardenCloudRegion, ProviderCredentials), JsError> {
        if sealed.len() > MAX_ARMORED_BYTES
            || destination.device_public_key != recipient.public_key()
        {
            return Err(NookBitwardenCloudFailure::failure());
        }
        let ciphertext = AgeArmoredCiphertext::parse(sealed)
            .map_err(|_| NookBitwardenCloudFailure::failure())?;
        let plaintext = Zeroizing::new(
            recipient
                .open_utf8(&ciphertext)
                .map_err(|_| NookBitwardenCloudFailure::failure())?,
        );
        let Self::BitwardenCloudImport {
            destination: confirmed,
            issued_at_ms,
            region,
            credentials,
        } = serde_json::from_str(&plaintext).map_err(|_| NookBitwardenCloudFailure::failure())?;
        if confirmed != *destination
            || !(0.0..=DELIVERY_WINDOW_MS).contains(&(now_ms - issued_at_ms))
            || !credentials.admitted()
        {
            return Err(NookBitwardenCloudFailure::failure());
        }
        Ok((region, credentials))
    }
}

#[wasm_bindgen]
pub struct NookBitwardenImportEnvelope;

#[wasm_bindgen]
impl NookBitwardenImportEnvelope {
    /// Prepare the only ciphertext forwarded through extension runtime messaging.
    pub async fn seal_js(
        store_id: &str,
        region: NookBitwardenCloudRegion,
        email: String,
        client_id: String,
        client_secret: String,
        master_password: String,
    ) -> Result<String, NookBitwardenCloudFailure> {
        let credentials = ProviderCredentials {
            email: CredentialText(email),
            client_id: CredentialText(client_id),
            client_secret: CredentialText(client_secret),
            master_password: CredentialText(master_password),
        };
        let store = StoreId::parse(store_id).map_err(|_| NookBitwardenCloudFailure::Rejected)?;
        let destination =
            BitwardenImportGrant::resolve(&ExtensionPairingDatabase::read_all().await?, &store)
                .map_err(|_| NookBitwardenCloudFailure::Rejected)?;
        ImportConsent::BitwardenCloudImport {
            destination,
            region,
            issued_at_ms: js_sys::Date::now(),
            credentials,
        }
        .seal()
        .map_err(Into::into)
    }
}

#[wasm_bindgen]
pub struct NookBitwardenImportAuthorization {
    destination: NookBitwardenImportDestination,
    region: NookBitwardenCloudRegion,
    credentials: ProviderCredentials,
}

#[wasm_bindgen]
pub struct NookAuthorizedBitwardenSnapshot {
    snapshot: NookBitwardenCloudImport,
    password: CredentialText,
}

#[wasm_bindgen]
impl NookBitwardenImportAuthorization {
    pub async fn download_js(
        mut self,
        signal: &AbortSignal,
    ) -> Result<NookAuthorizedBitwardenSnapshot, NookBitwardenCloudFailure> {
        if signal.aborted() {
            return Err(NookBitwardenCloudFailure::Rejected);
        }
        let snapshot = NookBitwardenCloudImport::connect_js(
            self.region,
            self.credentials.email.take(),
            self.credentials.client_id.take(),
            self.credentials.client_secret.take(),
            self.destination,
            signal,
        )
        .await?;
        if signal.aborted() {
            return Err(NookBitwardenCloudFailure::Rejected);
        }
        Ok(NookAuthorizedBitwardenSnapshot {
            snapshot,
            password: self.credentials.master_password,
        })
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Only the protected device holding this approval's private key can open the request.
    pub async fn open_bitwarden_cloud_envelope_js(
        &mut self,
        store_id: &str,
        sealed: &str,
    ) -> Result<NookBitwardenImportAuthorization, NookBitwardenCloudFailure> {
        let destination = self.authorize_bitwarden_import_js(store_id).await?;
        let (region, credentials) = ImportConsent::open(
            sealed,
            &self
                .device_identity()
                .map_err(|_| NookBitwardenCloudFailure::Rejected)?,
            &destination.grant,
            js_sys::Date::now(),
        )?;
        Ok(NookBitwardenImportAuthorization {
            destination,
            region,
            credentials,
        })
    }

    pub async fn commit_bitwarden_envelope_js(
        &mut self,
        mut source: NookAuthorizedBitwardenSnapshot,
        signal: &AbortSignal,
    ) -> Result<NookImportResult, NookBitwardenCloudFailure> {
        if signal.aborted() {
            return Err(NookBitwardenCloudFailure::Rejected);
        }
        self.import_bitwarden_cloud_js(source.snapshot, source.password.take(), signal)
            .await
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use nook_companion_core::ExtensionPairingApprovalEpochMilliseconds;
    use nook_core::SigningIdentity;
    use wasm_bindgen_test::wasm_bindgen_test;

    struct Fixture {
        device: DeviceIdentity,
    }

    impl Fixture {
        fn new() -> anyhow::Result<Self> {
            Ok(Self {
                device: DeviceIdentity::generate()?,
            })
        }

        fn grant(&self) -> anyhow::Result<BitwardenImportGrant> {
            Ok(BitwardenImportGrant {
                vault_store_id: StoreId::parse("store_abcdefghijk")?,
                device_id: self.device.app_id().clone(),
                device_public_key: self.device.public_key(),
                device_signing_public_key: SigningIdentity::from_seed_hex_stored(&"ab".repeat(32))?
                    .public_key(),
                approved_at: ExtensionPairingApprovalEpochMilliseconds::MINIMUM,
            })
        }

        fn consent(&self) -> anyhow::Result<ImportConsent> {
            Ok(ImportConsent::BitwardenCloudImport {
                destination: self.grant()?,
                region: NookBitwardenCloudRegion::Eu,
                issued_at_ms: 100.0,
                credentials: ProviderCredentials {
                    email: CredentialText("synthetic@example.invalid".into()),
                    client_id: CredentialText("user.synthetic".into()),
                    client_secret: CredentialText("synthetic-api-token".into()),
                    master_password: CredentialText("fixture-password".into()),
                },
            })
        }
    }

    #[wasm_bindgen_test]
    fn only_current_recipient_can_open_source_credentials() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let sealed = fixture
            .consent()?
            .seal()
            .map_err(|_| anyhow::anyhow!("seal failed"))?;
        for secret in [
            "synthetic@example.invalid",
            "synthetic-api-token",
            "fixture-password",
        ] {
            assert!(!sealed.contains(secret));
        }
        let grant = fixture.grant()?;
        let (region, opened) = ImportConsent::open(&sealed, &fixture.device, &grant, 100.0)
            .map_err(|_| anyhow::anyhow!("open failed"))?;
        assert!(matches!(region, NookBitwardenCloudRegion::Eu));
        assert_eq!(opened.master_password.0, "fixture-password");
        let other = Fixture::new()?;
        assert!(ImportConsent::open(&sealed, &other.device, &other.grant()?, 101.0).is_err());
        let mut replaced = fixture.grant()?;
        replaced.approved_at = serde_json::from_str("200")?;
        assert!(ImportConsent::open(&sealed, &fixture.device, &replaced, 201.0).is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn rejects_stale_future_malformed_and_unrelated_envelopes() -> anyhow::Result<()> {
        let fixture = Fixture::new()?;
        let grant = fixture.grant()?;
        let sealed = fixture
            .consent()?
            .seal()
            .map_err(|_| anyhow::anyhow!("seal failed"))?;
        for now in [99.0, 101.0 + DELIVERY_WINDOW_MS] {
            assert!(ImportConsent::open(&sealed, &fixture.device, &grant, now).is_err());
        }
        let unrelated = grant
            .device_public_key
            .seal_bytes(br#"{"operation":"other"}"#)?;
        for raw in ["not age armor", unrelated.as_str()] {
            assert!(ImportConsent::open(raw, &fixture.device, &grant, 101.0).is_err());
        }
        Ok(())
    }
}
