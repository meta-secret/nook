#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use crate::NookError;
use nook_core::StoreId;
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StoreIdPresenceError {
    #[error("vault store identity is absent")]
    Absent,
    #[error(transparent)]
    Invalid(#[from] nook_core::ValidationError),
}

impl From<StoreIdPresenceError> for NookError {
    fn from(value: StoreIdPresenceError) -> Self {
        match value {
            StoreIdPresenceError::Absent => {
                Self::Precondition(nook_core::EnginePrecondition::VaultStoreUninitialized)
            }
            StoreIdPresenceError::Invalid(error) => Self::Validation(error),
        }
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone)]
pub struct NookStoreId(StoreId);

impl From<StoreId> for NookStoreId {
    fn from(value: StoreId) -> Self {
        Self(value)
    }
}

#[wasm_bindgen]
impl NookStoreId {
    #[wasm_bindgen(getter)]
    pub fn value(&self) -> String {
        let Self(store_id) = self;
        store_id.to_string()
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookStoreIdPresenceState {
    Absent,
    Present,
}

#[wasm_bindgen]
pub struct NookStoreIdPresence(Option<NookStoreId>);

impl TryFrom<&str> for NookStoreIdPresence {
    type Error = StoreIdPresenceError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value.trim() {
            "" => Ok(Self(None)),
            _ => Ok(Self(Some(NookStoreId::from(StoreId::parse(value)?)))),
        }
    }
}

impl<'a> TryFrom<&'a NookStoreIdPresence> for &'a NookStoreId {
    type Error = StoreIdPresenceError;

    fn try_from(presence: &'a NookStoreIdPresence) -> Result<Self, Self::Error> {
        let NookStoreIdPresence(store_id) = presence;
        store_id.as_ref().ok_or(StoreIdPresenceError::Absent)
    }
}

#[wasm_bindgen]
impl NookStoreIdPresence {
    #[wasm_bindgen(getter)]
    pub fn state(&self) -> NookStoreIdPresenceState {
        match self.0 {
            Some(_) => NookStoreIdPresenceState::Present,
            None => NookStoreIdPresenceState::Absent,
        }
    }

    pub fn store_id(&self) -> Result<NookStoreId, crate::NookRejection> {
        <&NookStoreId>::try_from(self).cloned().map_err(Into::into)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct StoreIdValueScenario;

    impl StoreIdValueScenario {
        fn valid() -> &'static str {
            "store_abcdefghijk"
        }
    }

    #[test]
    fn generated_store_id_has_an_explicit_string_edge() -> Result<(), StoreIdPresenceError> {
        let presence = NookStoreIdPresence::try_from(StoreIdValueScenario::valid())?;
        assert_eq!(presence.state(), NookStoreIdPresenceState::Present);
        let store_id = <&NookStoreId>::try_from(&presence)?;
        assert_eq!(store_id.value(), StoreIdValueScenario::valid());
        Ok(())
    }

    #[test]
    fn absent_store_id_returns_a_typed_error_without_constructing_a_js_error()
    -> Result<(), StoreIdPresenceError> {
        let presence = NookStoreIdPresence::try_from("")?;
        assert_eq!(presence.state(), NookStoreIdPresenceState::Absent);
        assert!(matches!(
            <&NookStoreId>::try_from(&presence),
            Err(StoreIdPresenceError::Absent)
        ));
        Ok(())
    }

    #[test]
    fn malformed_store_id_preserves_core_validation() {
        assert!(matches!(
            NookStoreIdPresence::try_from("invalid"),
            Err(StoreIdPresenceError::Invalid(
                nook_core::ValidationError::StoreIdInvalid
            ))
        ));
    }
}
