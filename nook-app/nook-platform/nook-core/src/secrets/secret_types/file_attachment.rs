use crate::errors::{SecretPayloadError, SecretPayloadResult};
use crate::{FileAttachmentSecretForm, SecretPayloadYaml};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use std::fmt;
use zeroize::{Zeroize, Zeroizing};

/// Maximum decoded file size stored in a file-attachment secret (1 MiB).
pub const FILE_ATTACHMENT_MAX_BYTES: usize = 1_048_576;
const FILE_ATTACHMENT_MAX_TITLE_CHARS: usize = 256;
const FILE_ATTACHMENT_MAX_FILE_NAME_CHARS: usize = 255;
const FILE_ATTACHMENT_MAX_MIME_TYPE_CHARS: usize = 127;

/// Declared byte length of a file attachment's decoded content.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct FileAttachmentByteCount(u64);

impl From<u64> for FileAttachmentByteCount {
    fn from(value: u64) -> Self {
        Self(value)
    }
}

impl From<FileAttachmentByteCount> for u64 {
    fn from(value: FileAttachmentByteCount) -> Self {
        value.0
    }
}

impl Zeroize for FileAttachmentByteCount {
    fn zeroize(&mut self) {
        self.0.zeroize();
    }
}

/// Encrypted file blob stored as a vault secret.
///
/// Binary content is standard base64 so the browser can round-trip
/// `File` / `Blob` bytes without a custom codec. List projections expose only
/// metadata — never `content_base64`.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileAttachmentSecret {
    pub title: String,
    pub file_name: String,
    pub mime_type: String,
    pub size_bytes: FileAttachmentByteCount,
    pub content_base64: String,
}

impl fmt::Debug for FileAttachmentSecret {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("FileAttachmentSecret([REDACTED])")
    }
}

/// Both ingress paths borrow the original base64, even for the largest allowed file.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AttachmentView<'a> {
    title: &'a str,
    file_name: &'a str,
    mime_type: &'a str,
    size_bytes: FileAttachmentByteCount,
    content_base64: &'a str,
}

impl<'a> From<&'a FileAttachmentSecretForm> for AttachmentView<'a> {
    fn from(form: &'a FileAttachmentSecretForm) -> Self {
        Self {
            title: match form.title.trim() {
                "" => &form.file_name,
                _ => &form.title,
            },
            file_name: &form.file_name,
            mime_type: match form.mime_type.trim() {
                "" => "application/octet-stream",
                _ => &form.mime_type,
            },
            size_bytes: form.size_bytes,
            content_base64: &form.content_base64,
        }
    }
}

impl<'a> From<&'a FileAttachmentSecret> for AttachmentView<'a> {
    fn from(file: &'a FileAttachmentSecret) -> Self {
        Self {
            title: &file.title,
            file_name: &file.file_name,
            mime_type: &file.mime_type,
            size_bytes: file.size_bytes,
            content_base64: &file.content_base64,
        }
    }
}

/// A content decoder can only be entered after metadata has passed validation.
struct AttachmentMetadata<'a>(AttachmentView<'a>);

impl<'a> TryFrom<AttachmentView<'a>> for AttachmentMetadata<'a> {
    type Error = SecretPayloadError;

    fn try_from(file: AttachmentView<'a>) -> SecretPayloadResult<Self> {
        let title = file.title.trim();
        let name = file.file_name.trim();
        let mime = file.mime_type.trim();
        match title {
            "" => return Err(Self::invalid("title is required")),
            text if text.chars().count() > FILE_ATTACHMENT_MAX_TITLE_CHARS => {
                return Err(Self::invalid("title is too long"));
            }
            text if text.chars().any(char::is_control) => {
                return Err(Self::invalid("title contains control characters"));
            }
            _ => {}
        }
        match name {
            "" => return Err(Self::invalid("file name is required")),
            text if text.chars().count() > FILE_ATTACHMENT_MAX_FILE_NAME_CHARS => {
                return Err(Self::invalid("file name is too long"));
            }
            text if text.contains(['/', '\\', '\0']) => {
                return Err(Self::invalid("file name must not contain path separators"));
            }
            text if text.chars().any(char::is_control) => {
                return Err(Self::invalid("file name contains control characters"));
            }
            _ => {}
        }
        match mime {
            "" => Err(Self::invalid("mime type is required")),
            text if text.chars().count() > FILE_ATTACHMENT_MAX_MIME_TYPE_CHARS => {
                Err(Self::invalid("mime type is too long"))
            }
            text if text.chars().any(char::is_control) => {
                Err(Self::invalid("mime type contains control characters"))
            }
            text if text.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'+' | b'.')
            }) =>
            {
                Ok(Self(file))
            }
            _ => Err(Self::invalid("mime type has an invalid format")),
        }
    }
}

impl<'a> AttachmentMetadata<'a> {
    fn invalid(message: &str) -> SecretPayloadError {
        SecretPayloadError::InvalidFileAttachment {
            reason: message.to_owned(),
        }
    }

    fn admit(self) -> SecretPayloadResult<CheckedAttachment<'a>> {
        let Self(file) = self;
        let mut decoded = Zeroizing::new(Vec::new());
        STANDARD
            .decode_vec(file.content_base64, &mut decoded)
            .map_err(|_| Self::invalid("content is not valid standard base64"))?;
        let length = match decoded.len() {
            0 => return Err(Self::invalid("file content is empty")),
            bytes @ 1..=FILE_ATTACHMENT_MAX_BYTES => {
                FileAttachmentByteCount::from(u64::try_from(bytes).map_err(|_| {
                    Self::invalid("sizeBytes does not match decoded content length")
                })?)
            }
            _ => {
                return Err(Self::invalid(&format!(
                    "file exceeds the {FILE_ATTACHMENT_MAX_BYTES}-byte limit"
                )));
            }
        };
        match file.size_bytes {
            declared if declared != length => Err(Self::invalid(
                "sizeBytes does not match decoded content length",
            )),
            _ if Zeroizing::new(STANDARD.encode(decoded.as_slice())).as_str()
                != file.content_base64 =>
            {
                Err(Self::invalid("content is not canonical standard base64"))
            }
            _ => Ok(CheckedAttachment(file)),
        }
    }
}

/// The admitted borrow binds the file name, MIME type, byte count and canonical content.
#[derive(Serialize)]
#[serde(transparent)]
pub(super) struct CheckedAttachment<'a>(AttachmentView<'a>);

impl<'a> TryFrom<&'a FileAttachmentSecret> for CheckedAttachment<'a> {
    type Error = SecretPayloadError;
    fn try_from(file: &'a FileAttachmentSecret) -> SecretPayloadResult<Self> {
        AttachmentMetadata::try_from(AttachmentView::from(file))?.admit()
    }
}

impl TryFrom<&FileAttachmentSecretForm> for SecretPayloadYaml {
    type Error = SecretPayloadError;

    fn try_from(form: &FileAttachmentSecretForm) -> SecretPayloadResult<Self> {
        let checked = AttachmentMetadata::try_from(AttachmentView::from(form))?.admit()?;
        serde_yaml::to_string(&checked)
            .map(Self::from)
            .map_err(|_| SecretPayloadError::Serialize)
    }
}

impl FileAttachmentSecret {
    pub fn validate(&self) -> SecretPayloadResult<()> {
        CheckedAttachment::try_from(self).map(|_| ())
    }

    pub fn zeroize_plaintext(&mut self) {
        self.title.zeroize();
        self.file_name.zeroize();
        self.mime_type.zeroize();
        self.size_bytes.zeroize();
        self.content_base64.zeroize();
    }
}

impl Drop for FileAttachmentSecret {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl Zeroize for FileAttachmentSecret {
    fn zeroize(&mut self) {
        self.zeroize_plaintext();
    }
}

#[cfg(test)]
mod tests {
    use super::super::{SecretType, SecretValue};
    use super::*;
    use crate::SecretPayloadYaml;

    fn file_attachment() -> FileAttachmentSecret {
        let content = b"hello vault file";
        FileAttachmentSecret {
            title: "Recovery PDF".to_owned(),
            file_name: "recovery.pdf".to_owned(),
            mime_type: "application/pdf".to_owned(),
            size_bytes: (content.len() as u64).into(),
            content_base64: STANDARD.encode(content),
        }
    }

    #[test]
    fn file_attachment_payload_round_trips_as_yaml() -> anyhow::Result<()> {
        let value = SecretValue::FileAttachment(file_attachment());
        let yaml = SecretPayloadYaml::try_from(&value)?;
        let decoded = SecretValue::from_yaml(SecretType::FileAttachment, &yaml)?;
        assert_eq!(decoded, value);
        assert!(yaml.as_str().contains("fileName: recovery.pdf"));
        assert!(yaml.as_str().contains("mimeType: application/pdf"));
        assert!(yaml.as_str().contains("sizeBytes: 16"));
        Ok(())
    }

    #[test]
    fn file_attachment_validation_rejects_oversize_and_mismatched_length() {
        let mut oversize = file_attachment();
        let big = vec![7u8; FILE_ATTACHMENT_MAX_BYTES + 1];
        oversize.size_bytes = (big.len() as u64).into();
        oversize.content_base64 = STANDARD.encode(&big);
        assert!(oversize.validate().is_err());

        let mut mismatched = file_attachment();
        mismatched.size_bytes = 1.into();
        assert!(mismatched.validate().is_err());

        let mut path_name = file_attachment();
        path_name.file_name = "../escape.pdf".to_owned();
        assert!(path_name.validate().is_err());
    }

    #[test]
    fn malformed_and_empty_content_cannot_be_serialized() {
        let mut malformed = file_attachment();
        malformed.content_base64 = "abc!".to_owned();
        assert!(
            matches!(SecretPayloadYaml::try_from(&SecretValue::FileAttachment(malformed)),
            Err(SecretPayloadError::InvalidFileAttachment { reason }) if reason == "content is not valid standard base64")
        );
        let mut empty = file_attachment();
        empty.content_base64.clear();
        empty.size_bytes = 0.into();
        assert!(
            matches!(SecretPayloadYaml::try_from(&SecretValue::FileAttachment(empty)),
            Err(SecretPayloadError::InvalidFileAttachment { reason }) if reason == "file content is empty")
        );
    }

    #[test]
    fn file_attachment_debug_and_zeroize_redact_content() {
        let mut value = SecretValue::FileAttachment(file_attachment());
        let encoded_content = STANDARD.encode(b"hello vault file");
        let debug = format!("{value:?}");
        assert!(debug.contains("[REDACTED]"));
        assert!(!debug.contains(&encoded_content));

        value.zeroize_plaintext();
        let SecretValue::FileAttachment(value) = value else {
            panic!("expected file attachment");
        };
        assert!(value.content_base64.is_empty());
        assert!(value.file_name.is_empty());
        assert_eq!(value.size_bytes, 0.into());
    }
}
