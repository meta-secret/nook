use nook_companion_core::{
    AdmittedCompanionPairingApproval, CompanionExtensionPairingEndpoint,
    CompanionPairingApprovalAttempt, CompanionPairingProviderManifestDigest,
    CompanionPairingRequest, CompanionPairingRequestObservation,
    CompanionPairingWebsiteAuthorization, CompanionPairingWebsiteAuthorizationOutcome,
    CompanionWebsitePairingEndpoint, ConsumedCompanionPairingAuthority,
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
        let request = request
            .to_rust()
            .map_err(|_| JsError::new("Invalid typed WASM input."))?;

        Ok(Self {
            inner: CompanionExtensionPairingEndpoint::issue(request)
                .map_err(|error| JsError::new(&error.to_string()))?,
        })
    }

    pub fn request(&self) -> Result<tsify::Ts<CompanionPairingRequest>, wasm_bindgen::JsError> {
        let result = self
            .inner
            .request()
            .map_err(|error| JsError::new(&error.to_string()))?;
        Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM output could not be encoded."))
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
            inner: self
                .inner
                .take_authority()
                .map_err(|error| JsError::new(&error.to_string()))?,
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
        let attempt = attempt
            .to_rust()
            .map_err(|_| JsError::new("Invalid typed WASM input."))?;

        let authorized = self
            .inner
            .authorize_approval(attempt)
            .map_err(|failure| JsError::new(&format!("{failure:?}")))?;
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
        let observation = observation
            .to_rust()
            .map_err(|_| JsError::new("Invalid typed WASM input."))?;

        Ok(Self {
            inner: CompanionWebsitePairingEndpoint::admit(observation)
                .map_err(|error| JsError::new(&error.to_string()))?,
        })
    }

    pub fn request(&self) -> Result<tsify::Ts<CompanionPairingRequest>, wasm_bindgen::JsError> {
        let result = self
            .inner
            .request()
            .map_err(|error| JsError::new(&error.to_string()))?;
        Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM output could not be encoded."))
    }

    #[allow(clippy::needless_pass_by_value)]
    pub fn authorize(
        self,
        authorization: &tsify::Ts<CompanionPairingWebsiteAuthorization>,
        provider_manifest_digest: &tsify::Ts<CompanionPairingProviderManifestDigest>,
    ) -> Result<tsify::Ts<CompanionPairingWebsiteAuthorizationOutcome>, wasm_bindgen::JsError> {
        let authorization = authorization
            .to_rust()
            .map_err(|_| JsError::new("Invalid typed WASM input."))?;
        let provider_manifest_digest = provider_manifest_digest
            .to_rust()
            .map_err(|_| JsError::new("Invalid typed WASM input."))?;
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
        Tsify::into_ts(&result).map_err(|_| JsError::new("Typed WASM output could not be encoded."))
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
        fn epoch(value: &str) -> Result<CompanionPairingEpochMilliseconds, JsError> {
            serde_json::from_str(value)
                .map_err(|_| JsError::new("Pairing fixture could not be decoded."))
        }

        fn approval_timestamp(
            value: &str,
        ) -> Result<ExtensionPairingApprovalEpochMilliseconds, JsError> {
            serde_json::from_str(value)
                .map_err(|_| JsError::new("Pairing fixture could not be decoded."))
        }

        fn request() -> Result<CompanionPairingRequest, JsError> {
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

        fn approval() -> Result<CompanionPairingApproval, JsError> {
            Ok(CompanionPairingApproval {
                request: Self::request()?,
                vault_store_id: StoreId::before_genesis_placeholder(),
                vault_name: "Personal".to_owned(),
                approved_at: Self::approval_timestamp("100")?,
                provider_manifest_digest: CompanionPairingProviderManifestDigest::try_from(
                    "a".repeat(64).as_str(),
                )
                .map_err(|_| JsError::new("Pairing fixture could not be decoded."))?,
            })
        }
    }

    impl PairingProtocolFixture {
        fn malformed<T: Tsify>() -> Result<Ts<T>, JsError> {
            Ok(Ts::new_unchecked(
                serde_json::json!({"unexpected":true})
                    .serialize(&Serializer::json_compatible())
                    .map_err(|_| JsError::new("Malformed pairing fixture could not be encoded."))?,
            ))
        }
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn pairing_rejection_preserves_borrowed_request_and_observation() -> Result<(), JsError> {
        let mut expired = PairingProtocolFixture::request()?;
        expired.expires_at = PairingProtocolFixture::epoch("100")?;
        let expired_wire = expired
            .into_ts()
            .map_err(|_| JsError::new("Request could not be encoded."))?;
        assert!(NookCompanionPairingExtensionProtocol::new(&expired_wire).is_err());
        assert_eq!(
            expired_wire
                .to_rust()
                .map_err(|_| JsError::new("Request could not be decoded."))?,
            expired
        );
        let observation = CompanionPairingRequestObservation {
            request: PairingProtocolFixture::request()?,
            observed_at: PairingProtocolFixture::epoch("201")?,
        };
        let observation_wire = observation
            .into_ts()
            .map_err(|_| JsError::new("Observation could not be encoded."))?;
        assert!(NookCompanionPairingWebsiteProtocol::new(&observation_wire).is_err());
        assert_eq!(
            observation_wire
                .to_rust()
                .map_err(|_| JsError::new("Observation could not be decoded."))?,
            observation
        );
        let valid = PairingProtocolFixture::request()?;
        let valid_wire = valid
            .into_ts()
            .map_err(|_| JsError::new("Request could not be encoded."))?;
        let protocol = NookCompanionPairingExtensionProtocol::new(&valid_wire)?;
        assert_eq!(
            protocol
                .request()?
                .to_rust()
                .map_err(|_| JsError::new("Request could not be decoded."))?,
            valid
        );
        assert_eq!(
            valid_wire
                .to_rust()
                .map_err(|_| JsError::new("Request could not be decoded."))?,
            valid
        );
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
            .map_err(|_| JsError::new("Request could not be encoded."))?;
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
        .map_err(|_| JsError::new("Observation could not be encoded."))?;
        let digest = CompanionPairingProviderManifestDigest::try_from("b".repeat(64).as_str())?
            .into_ts()
            .map_err(|_| JsError::new("Digest could not be encoded."))?;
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
        .map_err(|_| JsError::new("Authorization could not be encoded."))?;
        let website = NookCompanionPairingWebsiteProtocol::new(&observation)?;
        assert!(
            website
                .authorize(&authorization, &PairingProtocolFixture::malformed()?)
                .is_err()
        );
        let authorization_after = authorization
            .to_rust()
            .map_err(|_| JsError::new("Authorization could not be decoded."))?;
        assert_eq!(
            authorization_after.request,
            PairingProtocolFixture::request()?
        );
        Ok(())
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn generated_pairing_endpoint_rejects_an_expired_request() -> Result<(), JsError> {
        let mut request = PairingProtocolFixture::request()?;
        request.expires_at = PairingProtocolFixture::epoch("100")?;
        assert!(
            NookCompanionPairingExtensionProtocol::new(
                &(request)
                    .into_ts()
                    .map_err(|_| JsError::new("Typed test input could not be encoded."))?
            )
            .is_err()
        );
        Ok(())
    }

    #[wasm_bindgen_test::wasm_bindgen_test]
    fn generated_authority_is_one_use_and_returns_opaque_admission() -> Result<(), JsError> {
        let protocol = NookCompanionPairingExtensionProtocol::new(
            &(PairingProtocolFixture::request()?)
                .into_ts()
                .map_err(|_| JsError::new("Typed test input could not be encoded."))?,
        )?;
        let authority = protocol.take_authority()?;
        let admission = authority.admit(
            &(CompanionPairingApprovalAttempt {
                approval: PairingProtocolFixture::approval()?,
                observed_at: PairingProtocolFixture::epoch("150")?,
            })
            .into_ts()
            .map_err(|_| JsError::new("Typed test input could not be encoded."))?,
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
                .map_err(|_| JsError::new("Typed test input could not be encoded."))?,
        )?;
        assert_eq!(
            extension
                .request()?
                .to_rust()
                .map_err(|_| JsError::new("Typed test output could not be decoded."))?
                .request_id,
            request.request_id
        );

        let website = NookCompanionPairingWebsiteProtocol::new(
            &(CompanionPairingRequestObservation {
                request: request.clone(),
                observed_at: PairingProtocolFixture::epoch("150")?,
            })
            .into_ts()
            .map_err(|_| JsError::new("Typed test input could not be encoded."))?,
        )?;
        assert_eq!(
            website
                .request()?
                .to_rust()
                .map_err(|_| JsError::new("Typed test output could not be decoded."))?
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
                .map_err(|_| JsError::new("Typed test input could not be encoded."))?,
                &(CompanionPairingProviderManifestDigest::try_from("b".repeat(64).as_str())
                    .map_err(|_| JsError::new("Pairing fixture could not be decoded."))?)
                .into_ts()
                .map_err(|_| JsError::new("Typed test input could not be encoded."))?,
            )
            .map_err(|_| JsError::new("Typed test operation failed."))?
            .to_rust()
            .map_err(|_| JsError::new("Typed test output could not be decoded."))?;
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
                .map_err(|_| JsError::new("Typed test input could not be encoded."))?
            )
            .is_err()
        );

        let rejected_website = NookCompanionPairingWebsiteProtocol::new(
            &(CompanionPairingRequestObservation {
                request: PairingProtocolFixture::request()?,
                observed_at: PairingProtocolFixture::epoch("150")?,
            })
            .into_ts()
            .map_err(|_| JsError::new("Typed test input could not be encoded."))?,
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
                .map_err(|_| JsError::new("Typed test input could not be encoded."))?,
                &(CompanionPairingProviderManifestDigest::try_from("b".repeat(64).as_str())
                    .map_err(|_| JsError::new("Pairing fixture could not be decoded."))?)
                .into_ts()
                .map_err(|_| JsError::new("Typed test input could not be encoded."))?,
            )
            .map_err(|_| JsError::new("Typed test operation failed."))?
            .to_rust()
            .map_err(|_| JsError::new("Typed test output could not be decoded."))?;
        assert!(matches!(
            rejected,
            CompanionPairingWebsiteAuthorizationOutcome::Rejected { .. }
        ));

        let protocol = NookCompanionPairingExtensionProtocol::new(
            &(PairingProtocolFixture::request()?)
                .into_ts()
                .map_err(|_| JsError::new("Typed test input could not be encoded."))?,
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
                    .map_err(|_| JsError::new("Typed test input could not be encoded."))?
                )
                .is_err()
        );
        Ok(())
    }
}
