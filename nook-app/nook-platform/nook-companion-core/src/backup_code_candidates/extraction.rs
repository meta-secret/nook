//! Bounded post-consent plaintext projection into the existing code extractor.
use super::{BackupCodeCandidates, BackupCodePageText};
use serde::{Deserialize, Serialize};
use tsify::Tsify;
use zeroize::Zeroizing;

#[derive(Serialize, Deserialize, Tsify)]
#[serde(try_from = "String")]
#[tsify(type = "string")]
pub struct AuthenticationBackupCodeText(Zeroizing<String>);

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("backup-code text exceeds the supported UTF-8 bound")]
pub struct AuthenticationBackupCodeTextError;

impl AuthenticationBackupCodeText {
    const MAX_BYTES: usize = 65_536;
}
impl TryFrom<String> for AuthenticationBackupCodeText {
    type Error = AuthenticationBackupCodeTextError;
    fn try_from(value: String) -> Result<Self, Self::Error> {
        let value = Zeroizing::new(value);
        if value.len() <= Self::MAX_BYTES {
            Ok(Self(value))
        } else {
            Err(AuthenticationBackupCodeTextError)
        }
    }
}

#[derive(Serialize, Deserialize, Tsify)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationBackupCodeExtractionRequest {
    text: AuthenticationBackupCodeText,
}
#[derive(Serialize, Tsify)]
pub struct AuthenticationBackupCodeExtraction {
    #[tsify(type = "string[]")]
    codes: BackupCodeCandidates,
}

impl AuthenticationBackupCodeText {
    fn extract(self) -> BackupCodeCandidates {
        let Self(text) = self;
        BackupCodePageText::from(text.as_str()).extract_backup_code_candidates()
    }
}

impl AuthenticationBackupCodeExtractionRequest {
    #[must_use]
    pub fn extract(self) -> AuthenticationBackupCodeExtraction {
        AuthenticationBackupCodeExtraction {
            codes: self.text.extract(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn action_projection_backup_preserves_extraction_and_output_bounds() -> anyhow::Result<()> {
        let text = (0..65)
            .map(|index| format!("CODE-{index:04}"))
            .collect::<Vec<_>>()
            .join("\n");
        let request = AuthenticationBackupCodeExtractionRequest {
            text: text.try_into()?,
        };
        let decoded: AuthenticationBackupCodeExtractionRequest =
            serde_json::from_str(&serde_json::to_string(&request)?)?;
        let result = decoded.extract();
        let expected = (0..64)
            .map(|index| format!("CODE-{index:04}"))
            .collect::<Vec<_>>();
        assert!(
            serde_json::to_value(&result)?.eq(&serde_json::json!({"codes":expected})),
            "expected the first 64 backup codes in page order"
        );
        let text = ["1".repeat(64), "2".repeat(65), "ordinary prose".to_owned()].join("\n");
        let result = AuthenticationBackupCodeExtractionRequest {
            text: text.try_into()?,
        }
        .extract();
        assert!(
            serde_json::to_value(&result)?.eq(&serde_json::json!({"codes":["1".repeat(64)]})),
            "only the code at the length limit should be retained"
        );
        Ok(())
    }
    #[test]
    fn action_projection_backup_rejects_whole_oversize_utf8_and_invalid_shape() -> anyhow::Result<()>
    {
        let text = "é".repeat(AuthenticationBackupCodeText::MAX_BYTES / 2);
        let request = AuthenticationBackupCodeExtractionRequest {
            text: text.try_into()?,
        };
        assert!(
            serde_json::to_value(request.extract())?.eq(&serde_json::json!({"codes":[]})),
            "non-code text at the byte limit should yield no candidates"
        );
        assert!(AuthenticationBackupCodeText::try_from("é".repeat(32_769)).is_err());
        assert!(
            serde_json::from_str::<AuthenticationBackupCodeExtractionRequest>(r#"{"text":false}"#)
                .is_err()
        );
        assert!(
            serde_json::from_str::<AuthenticationBackupCodeExtractionRequest>(
                r#"{"text":"","extra":true}"#
            )
            .is_err()
        );
        let empty = AuthenticationBackupCodeExtractionRequest {
            text: String::new().try_into()?,
        };
        assert!(
            serde_json::to_value(empty.extract())?.eq(&serde_json::json!({"codes":[]})),
            "empty text should yield no candidates"
        );
        Ok(())
    }
}
