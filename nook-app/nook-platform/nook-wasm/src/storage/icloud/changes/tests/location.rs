use super::{Change, Fixture, ICloudEventStore, ZoneIndex, ZonePage};
use crate::NookError;
use nook_core::{
    ICloudRequest, ICloudViolation, KeyringSegmentError, NamespaceError, NookFailure,
    ProtocolViolation, ProviderFailure, ProviderFailureCause, ProviderRequest, StoreSegmentError,
    ValidationError,
};
use std::error::Error;
#[cfg(target_arch = "wasm32")]
use wasm_bindgen_test::wasm_bindgen_test;

impl Fixture {
    fn rejected_location(&self, tag: &str) -> anyhow::Result<NookError> {
        let mut record = self.event(&self.vault);
        let Change::Event { name, fields, .. } = &mut record else {
            anyhow::bail!("expected an event record")
        };
        *name = ICloudEventStore::icloud_event_record_name(tag, &self.event);
        fields.location.value = tag.to_owned();
        let page = ZonePage::try_from(&self.page("next", vec![record]))?;
        let Err(error) = ZoneIndex::from(self).apply(page) else {
            anyhow::bail!("an invalid change location advanced the feed")
        };
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::ICloud(ICloudRequest::ChangesFetch),
                cause: ProviderFailureCause::Protocol(ProtocolViolation::ICloud(
                    ICloudViolation::EventLocationMismatch
                )),
            })
        );
        assert!(!format!("{error:?} {error}").contains("private"));
        Ok(error)
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn malformed_change_tags_keep_the_validation_cause() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    for tag in ["identity:private!", "vault:private!:idn_abcdefghijk"] {
        let error = fixture.rejected_location(tag)?;
        let Some(namespace) = error
            .source()
            .and_then(Error::source)
            .and_then(Error::source)
            .and_then(|source| source.downcast_ref::<NamespaceError>())
        else {
            anyhow::bail!("missing namespace error")
        };
        assert!(matches!(
            namespace
                .source()
                .and_then(Error::source)
                .and_then(|source| source.downcast_ref::<ValidationError>()),
            Some(ValidationError::StoreIdInvalid)
        ));
    }
    Ok(())
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn padded_change_tags_keep_the_spelling_error() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    for tag in [
        "identity: idn_private0001",
        "vault:store_private0001 :idn_abcdefghijk",
    ] {
        let error = fixture.rejected_location(tag)?;
        assert!(matches!(
            error
                .source()
                .and_then(Error::source)
                .and_then(Error::source)
                .and_then(|source| source.downcast_ref::<NamespaceError>()),
            Some(
                NamespaceError::Keyring(KeyringSegmentError::Noncanonical)
                    | NamespaceError::Store(StoreSegmentError::Noncanonical)
            )
        ));
    }
    Ok(())
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen_test)]
#[cfg_attr(not(target_arch = "wasm32"), test)]
fn unrelated_and_incomplete_change_tags_have_no_parser_failure() -> anyhow::Result<()> {
    let fixture = Fixture::new()?;
    for tag in ["private", "vault:store_private0001"] {
        let error = fixture.rejected_location(tag)?;
        assert!(error.source().is_none());
    }
    Ok(())
}
