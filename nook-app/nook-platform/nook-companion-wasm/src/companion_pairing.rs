use crate::WasmValueError;
use nook_companion_core::{
    AdmittedCompanionPairingApproval, CompanionExtensionPairingEndpoint,
    CompanionPairingApprovalAttempt, CompanionPairingFailure,
    CompanionPairingProviderManifestDigest, CompanionPairingRequest,
    CompanionPairingRequestObservation, CompanionPairingWebsiteAuthorization,
    CompanionPairingWebsiteAuthorizationOutcome, CompanionWebsitePairingEndpoint,
    ConsumedCompanionPairingAuthority,
};
use tsify::Tsify;
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

#[wasm_bindgen]
pub struct NookCompanionPairingExtensionProtocol {
    inner: CompanionExtensionPairingEndpoint,
}

#[wasm_bindgen]
impl NookCompanionPairingExtensionProtocol {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::needless_pass_by_value)]
    pub fn new(
        request: &tsify::Ts<CompanionPairingRequest>,
    ) -> Result<Self, wasm_bindgen::JsError> {
        let request = request.to_rust().map_err(WasmValueError::input)?;

        Ok(Self {
            inner: CompanionExtensionPairingEndpoint::issue(request)?,
        })
    }

    pub fn request(&self) -> Result<tsify::Ts<CompanionPairingRequest>, wasm_bindgen::JsError> {
        let result = self.inner.request();
        Tsify::into_ts(result).map_err(WasmValueError::output)
    }

    /// Request authority cannot be taken from a consumed protocol handle.
    /// ```compile_fail,E0382
    /// use nook_companion_wasm::NookCompanionPairingExtensionProtocol;
    /// fn consume_twice(protocol: NookCompanionPairingExtensionProtocol) {
    ///     let _ = protocol.take_authority();
    ///     let _ = protocol.take_authority();
    /// }
    /// ```
    pub fn take_authority(self) -> Result<NookCompanionPairingApprovalAuthority, JsError> {
        Ok(NookCompanionPairingApprovalAuthority {
            inner: self.inner.take_authority(),
        })
    }
}

#[wasm_bindgen]
pub struct NookCompanionPairingApprovalAuthority {
    inner: ConsumedCompanionPairingAuthority,
}

#[wasm_bindgen]
impl NookCompanionPairingApprovalAuthority {
    #[allow(clippy::needless_pass_by_value)]
    pub fn admit(
        self,
        attempt: &tsify::Ts<CompanionPairingApprovalAttempt>,
    ) -> Result<NookAdmittedCompanionPairingApproval, wasm_bindgen::JsError> {
        let attempt = attempt.to_rust().map_err(WasmValueError::input)?;

        let authorized = self.inner.authorize_approval(attempt).map_err(|error| {
            let failure = CompanionPairingFailure::from(error);
            JsError::new(&format!("{failure:?}"))
        })?;
        Ok(NookAdmittedCompanionPairingApproval {
            inner: authorized.admit(),
        })
    }
}

/// Opaque proof that one exact approval consumed its request authority.
#[wasm_bindgen]
pub struct NookAdmittedCompanionPairingApproval {
    #[allow(dead_code)]
    inner: AdmittedCompanionPairingApproval,
}

#[wasm_bindgen]
pub struct NookCompanionPairingWebsiteProtocol {
    inner: CompanionWebsitePairingEndpoint,
}

#[wasm_bindgen]
impl NookCompanionPairingWebsiteProtocol {
    #[wasm_bindgen(constructor)]
    #[allow(clippy::needless_pass_by_value)]
    pub fn new(
        observation: &tsify::Ts<CompanionPairingRequestObservation>,
    ) -> Result<Self, wasm_bindgen::JsError> {
        let observation = observation.to_rust().map_err(WasmValueError::input)?;

        Ok(Self {
            inner: CompanionWebsitePairingEndpoint::try_from(observation)?,
        })
    }

    pub fn request(&self) -> Result<tsify::Ts<CompanionPairingRequest>, wasm_bindgen::JsError> {
        let result = self.inner.request();
        Tsify::into_ts(result).map_err(WasmValueError::output)
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn authorize(
        self,
        authorization: &tsify::Ts<CompanionPairingWebsiteAuthorization>,
        provider_manifest_digest: &tsify::Ts<CompanionPairingProviderManifestDigest>,
    ) -> Result<tsify::Ts<CompanionPairingWebsiteAuthorizationOutcome>, wasm_bindgen::JsError> {
        let authorization = authorization.to_rust().map_err(WasmValueError::input)?;
        let provider_manifest_digest = provider_manifest_digest
            .to_rust()
            .map_err(WasmValueError::input)?;
        let result = {
            match self.inner.authorize(authorization) {
                Ok(authorized) => CompanionPairingWebsiteAuthorizationOutcome::Approved {
                    approval: Box::new(authorized.approve(provider_manifest_digest)),
                },
                Err(error) => CompanionPairingWebsiteAuthorizationOutcome::Rejected {
                    failure: error.into(),
                },
            }
        };
        Tsify::into_ts(&result).map_err(WasmValueError::output)
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use nook_companion_core::{
        CompanionPairingApproval, CompanionPairingEpochMilliseconds, CompanionPairingInstallation,
        ExtensionConnectScope, ExtensionPairingApprovalEpochMilliseconds,
        ExtensionPairingVaultType, StoreId,
    };
    use serde::Serialize;
    use serde_wasm_bindgen::Serializer;
    use tsify::{Ts, Tsify};
    use wasm_bindgen::JsError;

    struct PairingProtocolFixture;
    impl PairingProtocolFixture {
        fn epoch(value: &str) -> serde_json::Result<CompanionPairingEpochMilliseconds> {
            serde_json::from_str(value)
        }

        fn approval_timestamp(
            value: &str,
        ) -> serde_json::Result<ExtensionPairingApprovalEpochMilliseconds> {
            serde_json::from_str(value)
        }

        fn request() -> serde_json::Result<CompanionPairingRequest> {
            Ok(CompanionPairingRequest {
                request_id: "request-1".to_owned(),
                nonce: "nonce-1".to_owned(),
                issued_at: Self::epoch("100")?,
                expires_at: Self::epoch("200")?,
                vault_type: ExtensionPairingVaultType::Simple,
                installation: CompanionPairingInstallation {
                    extension_runtime_id: "runtime-1".to_owned(),
                    app_id: "app-1".to_owned(),
                    encryption_public_key: "age1extension".to_owned(),
                    signing_public_key: "signing-1".to_owned(),
                    installation_label: "Nook Extension".to_owned(),
                },
                scopes: vec![ExtensionConnectScope::VaultAccess],
            })
        }

        fn approval() -> Result<CompanionPairingApproval, crate::BridgeTestError> {
            Ok(CompanionPairingApproval {
                request: Self::request()?,
                vault_store_id: StoreId::before_genesis_placeholder(),
                vault_name: "Personal".to_owned(),
                approved_at: Self::approval_timestamp("100")?,
                provider_manifest_digest: CompanionPairingProviderManifestDigest::try_from(
                    "a".repeat(64),
                )?,
            })
        }
    }

    impl PairingProtocolFixture {
        fn malformed<T: Tsify>() -> Result<Ts<T>, crate::WasmValueError> {
            Ok(Ts::new_unchecked(
                serde_json::json!({"unexpected":true})
                    .serialize(&Serializer::json_compatible())
                    .map_err(WasmValueError::serialize)?,
            ))
        }
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn pairing_rejection_preserves_borrowed_request_and_observation() -> Result<(), JsError> {
        let mut expired = PairingProtocolFixture::request()?;
        expired.expires_at = PairingProtocolFixture::epoch("100")?;
        let expired_wire = expired.into_ts().map_err(WasmValueError::encode)?;
        assert!(NookCompanionPairingExtensionProtocol::new(&expired_wire).is_err());
        assert_eq!(
            expired_wire.to_rust().map_err(WasmValueError::decode)?,
            expired
        );
        let observation = CompanionPairingRequestObservation {
            request: PairingProtocolFixture::request()?,
            observed_at: PairingProtocolFixture::epoch("201")?,
        };
        let observation_wire = observation.into_ts().map_err(WasmValueError::encode)?;
        assert!(NookCompanionPairingWebsiteProtocol::new(&observation_wire).is_err());
        assert_eq!(
            observation_wire.to_rust().map_err(WasmValueError::decode)?,
            observation
        );
        let valid = PairingProtocolFixture::request()?;
        let valid_wire = valid.into_ts().map_err(WasmValueError::encode)?;
        let protocol = NookCompanionPairingExtensionProtocol::new(&valid_wire)?;
        assert_eq!(
            protocol
                .request()?
                .to_rust()
                .map_err(WasmValueError::decode)?,
            valid
        );
        assert_eq!(valid_wire.to_rust().map_err(WasmValueError::decode)?, valid);
        Ok(())
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn malformed_pairing_values_cannot_construct_or_authorize_protocols() -> Result<(), JsError> {
        assert!(
            NookCompanionPairingExtensionProtocol::new(&PairingProtocolFixture::malformed()?)
                .is_err()
        );
        assert!(
            NookCompanionPairingWebsiteProtocol::new(&PairingProtocolFixture::malformed()?)
                .is_err()
        );
        let request = PairingProtocolFixture::request()?
            .into_ts()
            .map_err(WasmValueError::encode)?;
        let authority = NookCompanionPairingExtensionProtocol::new(&request)?.take_authority()?;
        assert!(
            authority
                .admit(&PairingProtocolFixture::malformed()?)
                .is_err()
        );
        let observation = CompanionPairingRequestObservation {
            request: PairingProtocolFixture::request()?,
            observed_at: PairingProtocolFixture::epoch("150")?,
        }
        .into_ts()
        .map_err(WasmValueError::encode)?;
        let digest = CompanionPairingProviderManifestDigest::try_from("b".repeat(64))?
            .into_ts()
            .map_err(WasmValueError::encode)?;
        let website = NookCompanionPairingWebsiteProtocol::new(&observation)?;
        assert!(
            website
                .authorize(&PairingProtocolFixture::malformed()?, &digest)
                .is_err()
        );
        let authorization = CompanionPairingWebsiteAuthorization {
            request: PairingProtocolFixture::request()?,
            observed_at: PairingProtocolFixture::epoch("175")?,
            vault_store_id: StoreId::before_genesis_placeholder(),
            vault_name: "Personal".to_owned(),
            approved_at: PairingProtocolFixture::approval_timestamp("175")?,
        }
        .into_ts()
        .map_err(WasmValueError::encode)?;
        let website = NookCompanionPairingWebsiteProtocol::new(&observation)?;
        assert!(
            website
                .authorize(&authorization, &PairingProtocolFixture::malformed()?)
                .is_err()
        );
        let authorization_after = authorization.to_rust().map_err(WasmValueError::decode)?;
        assert_eq!(
            authorization_after.request,
            PairingProtocolFixture::request()?
        );
        Ok(())
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn generated_authority_is_one_use_and_returns_opaque_admission() -> Result<(), JsError> {
        let protocol = NookCompanionPairingExtensionProtocol::new(
            &(PairingProtocolFixture::request()?)
                .into_ts()
                .map_err(WasmValueError::encode)?,
        )?;
        let authority = protocol.take_authority()?;
        let admission = authority.admit(
            &(CompanionPairingApprovalAttempt {
                approval: PairingProtocolFixture::approval()?,
                observed_at: PairingProtocolFixture::epoch("150")?,
            })
            .into_ts()
            .map_err(WasmValueError::encode)?,
        )?;
        drop(admission);
        Ok(())
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn generated_pairing_protocols_preserve_request_and_website_authorization()
    -> Result<(), JsError> {
        let request = PairingProtocolFixture::request()?;
        let extension = NookCompanionPairingExtensionProtocol::new(
            &(request.clone())
                .into_ts()
                .map_err(WasmValueError::encode)?,
        )?;
        assert_eq!(
            extension
                .request()?
                .to_rust()
                .map_err(WasmValueError::decode)?
                .request_id,
            request.request_id
        );

        let website = NookCompanionPairingWebsiteProtocol::new(
            &(CompanionPairingRequestObservation {
                request: request.clone(),
                observed_at: PairingProtocolFixture::epoch("150")?,
            })
            .into_ts()
            .map_err(WasmValueError::encode)?,
        )?;
        assert_eq!(
            website
                .request()?
                .to_rust()
                .map_err(WasmValueError::decode)?
                .nonce,
            request.nonce
        );
        let outcome = website
            .authorize(
                &(CompanionPairingWebsiteAuthorization {
                    request,
                    observed_at: PairingProtocolFixture::epoch("175")?,
                    vault_store_id: StoreId::before_genesis_placeholder(),
                    vault_name: "Personal".to_owned(),
                    approved_at: PairingProtocolFixture::approval_timestamp("175")?,
                })
                .into_ts()
                .map_err(WasmValueError::encode)?,
                &(CompanionPairingProviderManifestDigest::try_from("b".repeat(64))?)
                    .into_ts()
                    .map_err(WasmValueError::encode)?,
            )?
            .to_rust()
            .map_err(WasmValueError::decode)?;
        assert!(matches!(
            outcome,
            CompanionPairingWebsiteAuthorizationOutcome::Approved { .. }
        ));

        let mut expired = PairingProtocolFixture::request()?;
        expired.expires_at = PairingProtocolFixture::epoch("100")?;
        assert!(
            NookCompanionPairingWebsiteProtocol::new(
                &(CompanionPairingRequestObservation {
                    request: expired,
                    observed_at: PairingProtocolFixture::epoch("150")?,
                })
                .into_ts()
                .map_err(WasmValueError::encode)?
            )
            .is_err()
        );

        let rejected_website = NookCompanionPairingWebsiteProtocol::new(
            &(CompanionPairingRequestObservation {
                request: PairingProtocolFixture::request()?,
                observed_at: PairingProtocolFixture::epoch("150")?,
            })
            .into_ts()
            .map_err(WasmValueError::encode)?,
        )?;
        let rejected = rejected_website
            .authorize(
                &(CompanionPairingWebsiteAuthorization {
                    request: PairingProtocolFixture::request()?,
                    observed_at: PairingProtocolFixture::epoch("149")?,
                    vault_store_id: StoreId::before_genesis_placeholder(),
                    vault_name: "Personal".to_owned(),
                    approved_at: PairingProtocolFixture::approval_timestamp("149")?,
                })
                .into_ts()
                .map_err(WasmValueError::encode)?,
                &(CompanionPairingProviderManifestDigest::try_from("b".repeat(64))?)
                    .into_ts()
                    .map_err(WasmValueError::encode)?,
            )?
            .to_rust()
            .map_err(WasmValueError::decode)?;
        assert!(matches!(
            rejected,
            CompanionPairingWebsiteAuthorizationOutcome::Rejected { .. }
        ));

        let protocol = NookCompanionPairingExtensionProtocol::new(
            &(PairingProtocolFixture::request()?)
                .into_ts()
                .map_err(WasmValueError::encode)?,
        )?;
        let authority = protocol.take_authority()?;
        let mut invalid_approval = PairingProtocolFixture::approval()?;
        invalid_approval.request.request_id = "different-request".to_owned();
        assert!(
            authority
                .admit(
                    &(CompanionPairingApprovalAttempt {
                        approval: invalid_approval,
                        observed_at: PairingProtocolFixture::epoch("150")?,
                    })
                    .into_ts()
                    .map_err(WasmValueError::encode)?
                )
                .is_err()
        );
        Ok(())
    }
}
