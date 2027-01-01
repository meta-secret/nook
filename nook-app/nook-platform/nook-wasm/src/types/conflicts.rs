use super::NookError;
use crate::{TypedBoundaryError, TypedOutput};
use js_sys::JsString;
use nook_core::{EventId, SecretId, SecretReplacementConflict};
use std::collections::BTreeMap;
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::wasm_bindgen;

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookReplacementCandidate {
    event_id: JsString,
    secret_id: JsString,
}

impl TryFrom<&(EventId, SecretId)> for NookReplacementCandidate {
    type Error = TypedBoundaryError;

    fn try_from((event, secret): &(EventId, SecretId)) -> Result<Self, Self::Error> {
        Ok(Self {
            event_id: event
                .encode()?
                .js_value()
                .dyn_into()
                .map_err(|_| TypedBoundaryError::Output)?,
            secret_id: secret
                .encode()?
                .js_value()
                .dyn_into()
                .map_err(|_| TypedBoundaryError::Output)?,
        })
    }
}

#[wasm_bindgen]
impl NookReplacementCandidate {
    #[wasm_bindgen(getter, js_name = eventId)]
    pub fn event_id(&self) -> JsString {
        self.event_id.clone()
    }

    #[wasm_bindgen(getter, js_name = secretId)]
    pub fn secret_id(&self) -> JsString {
        self.secret_id.clone()
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookReplacementConflict {
    heads: Vec<EventId>,
    conflict: SecretReplacementConflict,
    old_secret_id: JsString,
    candidates: Vec<NookReplacementCandidate>,
}

impl PartialEq for NookReplacementConflict {
    fn eq(&self, other: &Self) -> bool {
        self.heads == other.heads && self.conflict == other.conflict
    }
}

impl Eq for NookReplacementConflict {}

#[wasm_bindgen]
impl NookReplacementConflict {
    /// Own the rendered choices across an asynchronous save, even if the dialog closes.
    #[must_use]
    pub fn snapshot(&self) -> Self {
        self.clone()
    }

    #[wasm_bindgen(getter, js_name = oldSecretId)]
    pub fn old_secret_id(&self) -> JsString {
        self.old_secret_id.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn candidates(&self) -> Vec<NookReplacementCandidate> {
        self.candidates.clone()
    }

    #[wasm_bindgen(getter, js_name = candidateSecretIds)]
    pub fn candidate_secret_ids(&self) -> Vec<JsString> {
        self.candidates
            .iter()
            .map(NookReplacementCandidate::secret_id)
            .collect()
    }
}

impl NookReplacementConflict {
    pub(crate) fn heads(&self) -> &[EventId] {
        &self.heads
    }

    pub(crate) fn into_heads(self) -> Vec<EventId> {
        self.heads
    }

    pub(crate) fn displayed_choices(&self) -> &SecretReplacementConflict {
        &self.conflict
    }

    pub(crate) fn replacement_conflicts_to_vec(
        heads: &[EventId],
        conflicts: BTreeMap<SecretId, SecretReplacementConflict>,
    ) -> Result<Vec<Self>, NookError> {
        conflicts
            .into_values()
            .map(|conflict| {
                let old_secret_id = conflict
                    .old_secret_id
                    .encode()?
                    .js_value()
                    .dyn_into()
                    .map_err(|_| TypedBoundaryError::Output)?;
                let candidates = conflict
                    .candidates
                    .iter()
                    .map(NookReplacementCandidate::try_from)
                    .collect::<Result<_, _>>()?;
                Ok(Self {
                    heads: heads.to_vec(),
                    conflict,
                    old_secret_id,
                    candidates,
                })
            })
            .collect()
    }
}

#[wasm_bindgen]
#[derive(Clone)]
pub struct NookSecurityConflict {
    events: Vec<String>,
    reasons: Vec<String>,
}

#[wasm_bindgen]
impl NookSecurityConflict {
    #[wasm_bindgen]
    pub fn from_display_parts(events: Vec<String>, reasons: Vec<String>) -> Self {
        Self { events, reasons }
    }

    #[wasm_bindgen(getter)]
    pub fn events(&self) -> Vec<String> {
        self.events.clone()
    }

    #[wasm_bindgen(getter)]
    pub fn reasons(&self) -> Vec<String> {
        self.reasons.clone()
    }
}

impl NookSecurityConflict {
    pub(crate) fn security_conflicts_to_vec(
        conflicts: Vec<nook_core::SecurityConflict>,
    ) -> Result<Vec<NookSecurityConflict>, NookError> {
        conflicts
            .into_iter()
            .map(|conflict| {
                Ok(NookSecurityConflict {
                    events: conflict
                        .events
                        .into_iter()
                        .map(|event| event.as_str().to_owned())
                        .collect(),
                    reasons: conflict
                        .reasons
                        .into_iter()
                        .map(|reason| reason.as_str().to_owned())
                        .collect(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod projection_conflict_tests {
    use super::*;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn replacement_conflict_exposes_candidate_ids_without_web_mapping() -> anyhow::Result<()> {
        let displayed = SecretReplacementConflict {
            old_secret_id: SecretId::parse("secret_abcdefghijk")?,
            candidates: [
                (
                    EventId::from_sha256_hex(&"00".repeat(32))?,
                    SecretId::parse("secret_aaaaaaaaaaa")?,
                ),
                (
                    EventId::from_sha256_hex(&"01".repeat(32))?,
                    SecretId::parse("secret_bbbbbbbbbbb")?,
                ),
            ]
            .into(),
        };
        let conflicts = NookReplacementConflict::replacement_conflicts_to_vec(
            &[],
            [(displayed.old_secret_id.clone(), displayed.clone())].into(),
        )?;
        let [conflict] = conflicts.as_slice() else {
            anyhow::bail!("missing displayed conflict");
        };
        assert_eq!(conflict.old_secret_id(), "secret_abcdefghijk");
        let projected = conflict.candidate_secret_ids();
        assert_eq!(projected, ["secret_aaaaaaaaaaa", "secret_bbbbbbbbbbb"]);
        let candidates = conflict.candidates();
        for (candidate, (event_id, secret_id)) in candidates.iter().zip(&displayed.candidates) {
            assert_eq!(
                &serde_wasm_bindgen::from_value::<EventId>(candidate.event_id().into())?,
                event_id
            );
            assert_eq!(
                &serde_wasm_bindgen::from_value::<SecretId>(candidate.secret_id().into())?,
                secret_id
            );
        }
        assert_eq!(candidates[0].secret_id(), projected[0]);
        assert_eq!(candidates[1].secret_id(), projected[1]);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn security_conflict_display_parts_are_owned_by_wasm() {
        let conflict = NookSecurityConflict::from_display_parts(
            vec!["event-a".to_owned()],
            vec!["password-rotated".to_owned()],
        );

        assert_eq!(conflict.events(), vec!["event-a".to_owned()]);
        assert_eq!(conflict.reasons(), vec!["password-rotated".to_owned()]);
    }
}
