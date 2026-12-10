//! Decode structured clone values without losing persisted UTF-16 data.
use super::{NookError, SimpleGeneration, VaultGenerationValue};
use js_sys::{Array, JsString, Object, Uint8Array};
use wasm_bindgen::JsCast;

impl SimpleGeneration {
    pub(super) fn decode_rows(
        keys: &Array,
        values: &Array,
    ) -> Result<Vec<(String, VaultGenerationValue)>, NookError> {
        if keys.length() != values.length() {
            return Err(Self::failure());
        }
        let mut rows = Vec::with_capacity(keys.length() as usize);
        for (key, value) in keys.iter().zip(values.iter()) {
            let key = key.dyn_into::<JsString>().map_err(|_| Self::failure())?;
            let key = Self::text(&key)?;
            let row = if let Some(text) = value.dyn_ref::<JsString>() {
                VaultGenerationValue::Text(Self::text(text)?)
            } else if let Some(bytes) = value.dyn_ref::<Uint8Array>() {
                VaultGenerationValue::Bytes(bytes.to_vec())
            } else if let Some(list) = value.dyn_ref::<Array>() {
                let strings = list
                    .iter()
                    .map(|item| {
                        let string = item.dyn_into::<JsString>().map_err(|_| Self::failure())?;
                        Self::text(&string)
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                VaultGenerationValue::TextList(strings)
            } else {
                return Err(Self::failure());
            };
            rows.push((key, row));
        }
        Ok(rows)
    }

    /// JS strings may contain lone UTF-16 surrogates. A lossy UTF-8
    /// conversion would make two distinct persisted values compare equal.
    pub(super) fn text(value: &JsString) -> Result<String, NookError> {
        let text = String::from(value);
        if !Object::is(value, &JsString::from(text.as_str())) {
            return Err(Self::failure());
        }
        Ok(text)
    }
}
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser {
    use super::{Array, JsString, SimpleGeneration};
    use wasm_bindgen_test::wasm_bindgen_test;
    #[wasm_bindgen_test]
    fn rejects_nonroundtripping_dom_strings_in_keys_values_and_lists() {
        let lone = JsString::from_char_code(&[0xD800]);
        let ordinary = Array::of1(&JsString::from("text"));
        let invalid = Array::of1(&lone);
        let invalid_list = Array::of1(&invalid);
        for (keys, values) in [
            (&invalid, &ordinary),
            (&ordinary, &invalid),
            (&ordinary, &invalid_list),
        ] {
            assert!(SimpleGeneration::decode_rows(keys, values).is_err());
        }
    }
}
