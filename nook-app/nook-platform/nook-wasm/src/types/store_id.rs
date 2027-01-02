#![expect(clippy::float_cmp, reason = "wasm-bindgen compares exact JS enum tags")]

use crate::TypedOutput;
use nook_core::{EngineFailure, EnginePrecondition, NookFailure, StoreId};
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StoreIdPresenceError {
    #[error("vault store identity is absent")]
    Absent,
    #[error("{0}")]
    Invalid(#[from] nook_core::ValidationError),
}

impl From<&StoreIdPresenceError> for NookFailure {
    fn from(value: &StoreIdPresenceError) -> Self {
        match value {
            StoreIdPresenceError::Absent => Self::Engine(EngineFailure::Precondition(
                EnginePrecondition::VaultStoreUninitialized,
            )),
            StoreIdPresenceError::Invalid(error) => Self::from(error),
        }
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone)]
pub struct NookStoreId {
    value: tsify::Ts<StoreId>,
}

impl TryFrom<&StoreId> for NookStoreId {
    type Error = crate::TypedBoundaryError;

    fn try_from(store_id: &StoreId) -> Result<Self, Self::Error> {
        Ok(Self {
            value: store_id.encode()?,
        })
    }
}

#[wasm_bindgen]
impl NookStoreId {
    #[wasm_bindgen(getter)]
    pub fn value(&self) -> tsify::Ts<StoreId> {
        self.value.clone()
    }
}

#[wasm_bindgen]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NookStoreIdPresenceState {
    Absent,
    Present,
}

enum VaultStoreIdentity {
    Absent,
    Present(StoreId),
}

#[wasm_bindgen]
pub struct NookStoreIdPresence(VaultStoreIdentity);

impl TryFrom<&str> for NookStoreIdPresence {
    type Error = StoreIdPresenceError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value.trim() {
            "" => Ok(Self(VaultStoreIdentity::Absent)),
            _ => Ok(Self(VaultStoreIdentity::Present(StoreId::parse(value)?))),
        }
    }
}

impl<'a> TryFrom<&'a NookStoreIdPresence> for &'a StoreId {
    type Error = StoreIdPresenceError;

    fn try_from(
        NookStoreIdPresence(identity): &'a NookStoreIdPresence,
    ) -> Result<Self, Self::Error> {
        match identity {
            VaultStoreIdentity::Absent => Err(StoreIdPresenceError::Absent),
            VaultStoreIdentity::Present(id) => Ok(id),
        }
    }
}

#[wasm_bindgen]
impl NookStoreIdPresence {
    #[wasm_bindgen(getter)]
    pub fn state(&self) -> NookStoreIdPresenceState {
        let Self(identity) = self;
        match identity {
            VaultStoreIdentity::Absent => NookStoreIdPresenceState::Absent,
            VaultStoreIdentity::Present(_) => NookStoreIdPresenceState::Present,
        }
    }

    pub fn store_id(&self) -> Result<NookStoreId, crate::NookRejection> {
        Ok(NookStoreId::try_from(<&StoreId>::try_from(self)?)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use crate::TypedInput;
    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test;

    #[cfg(target_arch = "wasm32")]
    #[wasm_bindgen_test]
    fn generated_store_id_has_an_explicit_string_edge() -> Result<(), crate::NookRejection> {
        let presence = crate::NookStoreIdPresence::try_from("store_abcdefghijk")?;
        assert_eq!(presence.state(), crate::NookStoreIdPresenceState::Present);
        let expected: nook_auth2::StoreId = StoreId::before_genesis_placeholder();
        let value: crate::NookStoreId = presence.store_id()?;
        assert_eq!(value.value().decode()?, expected);
        Ok(())
    }

    #[test]
    fn absent_store_id_returns_a_typed_error_without_constructing_a_js_error()
    -> Result<(), StoreIdPresenceError> {
        let presence = NookStoreIdPresence::try_from("")?;
        assert_eq!(presence.state(), NookStoreIdPresenceState::Absent);
        assert!(matches!(
            <&StoreId>::try_from(&presence),
            Err(StoreIdPresenceError::Absent)
        ));
        Ok(())
    }

    #[test]
    fn malformed_store_id_preserves_core_validation() {
        assert!(matches!(
            NookStoreIdPresence::try_from("store with spaces"),
            Err(StoreIdPresenceError::Invalid(
                nook_core::ValidationError::StoreIdInvalid
            ))
        ));
    }
}
