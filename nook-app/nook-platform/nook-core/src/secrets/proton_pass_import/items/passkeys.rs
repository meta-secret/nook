#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Proton Pass login passkeys from the JSON export.
//!
//! `WebClients` `passkeys/utils.ts` (`sanitizePasskey`) stores each passkey
//! with standard Base64 `content`, `credentialId`, `userHandle` and `userId`;
//! `item-proto.transformer.ts` keeps that shape in the export. `content` is
//! the proton-pass-common credential decoded by [`credential`]. The decoded
//! credential is authoritative: export labels must agree with it, and an
//! empty `rpId` (written when the site omitted `rp.id`) defers to it.
mod credential;

use super::{ImportText, ProtonPassItemData, fields::FieldAdmission};
use crate::secrets::passkey_import::{ImportedEs256Key, PasskeyImport, PasskeyImportRejection};
use crate::{
    PasskeySecret, PasskeySecretV1, ProtonPassPasskeyField as Field,
    ProtonPassPasskeySkipReason as Reason, ProtonPassPasskeySkips, SecretValue,
};
use base64::{
    Engine as _, alphabet,
    engine::{
        DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig, general_purpose::URL_SAFE_NO_PAD,
    },
};
use credential::{Credential, MessagePackRejection};
use nook_auth2::Base64Failure;
use serde::{Deserialize, de::IgnoredAny};
use std::{cmp::Ordering, fmt};
use thiserror::Error;
use zeroize::{ZeroizeOnDrop, Zeroizing};

/// Upper bound for one encoded `content` value; ES256 credentials use < 1 KiB.
const MAX_CONTENT_LEN: usize = 24 * 1024;

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum ProtonPasskeys {
    Entries(Vec<Entry>),
    Absent(()),
    Malformed(IgnoredAny),
}

impl Default for ProtonPasskeys {
    fn default() -> Self {
        Self::Absent(())
    }
}

impl fmt::Debug for ProtonPasskeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ProtonPasskeys([REDACTED])")
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Entry {
    Key(Box<ExportedKey>),
    Malformed(IgnoredAny),
}

#[derive(Deserialize, ZeroizeOnDrop)]
struct Encoded(String);

/// One `SanitizedPasskey`. Unlisted members (`keyId`, `domain`, `createTime`,
/// `note`, `creationData` and later additions) do not affect the credential.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ExportedKey {
    content: Encoded,
    #[serde(default)]
    credential_id: String,
    #[serde(default)]
    rp_id: String,
    #[serde(default)]
    rp_name: String,
    #[serde(default)]
    user_name: String,
    #[serde(default)]
    user_display_name: String,
    #[serde(default)]
    user_handle: String,
    #[serde(default)]
    user_id: String,
}

/// Keep safe decoding and validation causes until the report counts a skip.
#[derive(Debug, Error)]
pub(super) enum ProtonPasskeyRejection {
    #[error("unsupported Proton Pass credential: {0:?}")]
    Skipped(Reason),
    #[error("invalid Proton Pass passkey encoding for {field:?}")]
    Encoding {
        field: Field,
        #[source]
        source: Base64Failure,
    },
    #[error("invalid Proton Pass passkey envelope")]
    EnvelopeDecode(#[source] MessagePackRejection),
    #[error("invalid Proton Pass credential content")]
    CredentialDecode(#[source] MessagePackRejection),
    #[error("invalid Proton Pass passkey")]
    Credential(#[from] PasskeyImportRejection),
}

impl From<Reason> for ProtonPasskeyRejection {
    fn from(reason: Reason) -> Self {
        Self::Skipped(reason)
    }
}

impl From<ProtonPasskeyRejection> for Reason {
    fn from(rejection: ProtonPasskeyRejection) -> Self {
        match rejection {
            ProtonPasskeyRejection::Skipped(reason) => reason,
            ProtonPasskeyRejection::Encoding { field, .. } => Self::Base64(field),
            ProtonPasskeyRejection::EnvelopeDecode(error) => Self::EnvelopeDecode(error.into()),
            ProtonPasskeyRejection::CredentialDecode(error) => Self::CredentialDecode(error.into()),
            ProtonPasskeyRejection::Credential(error) => Self::from(error),
        }
    }
}

/// Standard or URL-safe Base64, padded or not, as written by export clients.
impl Field {
    const CONFIG: GeneralPurposeConfig =
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent);

    fn decode(self, encoded: &str) -> Result<Zeroizing<Vec<u8>>, ProtonPasskeyRejection> {
        let alphabet = if encoded.contains(['-', '_']) {
            &alphabet::URL_SAFE
        } else {
            &alphabet::STANDARD
        };
        let mut decoded = Zeroizing::new(Vec::new());
        GeneralPurpose::new(alphabet, Self::CONFIG)
            .decode_vec(encoded, &mut decoded)
            .map_err(|error| ProtonPasskeyRejection::Encoding {
                field: self,
                source: error.into(),
            })?;
        Ok(decoded)
    }
}

pub(super) struct Converted {
    pub(super) records: Vec<SecretValue>,
    pub(super) skips: ProtonPassPasskeySkips,
}

pub(super) enum LoginRetention {
    Keep,
    PasskeysOnly,
}

impl PasskeySecretV1 {
    fn compare_proton_login_name(&self, candidate: &str) -> Ordering {
        self.user_name.as_str().cmp(candidate)
    }
}

impl Converted {
    pub(super) fn login_retention(&self, data: &ProtonPassItemData) -> LoginRetention {
        // An ordinary login has no passkey payload to stand in for it.
        match self.records.as_slice() {
            [] if self.skips.is_empty() => return LoginRetention::Keep,
            [] | [_, ..] => {}
        }
        let content = &data.content;
        match FieldAdmission::from(&data.extra_fields) {
            FieldAdmission::NoFields => {}
            FieldAdmission::ExcludedOnly | FieldAdmission::Included => return LoginRetention::Keep,
        }
        match &content.totp_uri {
            ImportText::Present(_) => return LoginRetention::Keep,
            ImportText::Blank => {}
        }
        let 0 = content.password.len() else {
            return LoginRetention::Keep;
        };
        let "" = data.metadata.note.trim() else {
            return LoginRetention::Keep;
        };
        let mut urls = content.urls.iter().filter(|url| !url.trim().is_empty());
        let None = urls.nth(1) else {
            return LoginRetention::Keep;
        };
        match [
            &content.item_username,
            &content.username,
            &content.item_email,
        ]
        .into_iter()
        .map(|name| name.trim())
        .find(|name| {
            !name.is_empty()
                && !self.records.iter().any(|record| {
                    matches!(record, SecretValue::Passkey(key)
                        if key.compare_proton_login_name(name) == Ordering::Equal)
                })
        }) {
            Some(_) => LoginRetention::Keep,
            None => LoginRetention::PasskeysOnly,
        }
    }
}

impl From<ProtonPasskeys> for Converted {
    fn from(keys: ProtonPasskeys) -> Self {
        let result = Self {
            records: Vec::new(),
            skips: ProtonPassPasskeySkips::default(),
        };
        match keys {
            ProtonPasskeys::Entries(entries) => entries.into_iter().fold(result, Self::append),
            ProtonPasskeys::Malformed(_) => Self {
                skips: result.skips.record(Reason::MalformedEntry),
                ..result
            },
            ProtonPasskeys::Absent(()) => result,
        }
    }
}

impl Converted {
    #[must_use]
    fn append(mut self, entry: Entry) -> Self {
        let outcome = match entry {
            Entry::Key(key) => SecretValue::try_from(*key),
            Entry::Malformed(_) => Err(Reason::MalformedEntry.into()),
        };
        match outcome {
            Ok(value) => self.records.push(value),
            Err(rejection) => self.skips = self.skips.record(Reason::from(rejection)),
        }
        self
    }
}

impl From<PasskeyImportRejection> for Reason {
    fn from(rejection: PasskeyImportRejection) -> Self {
        match rejection {
            PasskeyImportRejection::CounterExhausted => Self::CounterExhausted,
            PasskeyImportRejection::InvalidKey(_) => Self::InvalidKey,
            PasskeyImportRejection::InvalidRecord { field, .. } => Self::InvalidRecord(field),
        }
    }
}

impl TryFrom<ExportedKey> for SecretValue {
    type Error = ProtonPasskeyRejection;

    fn try_from(export: ExportedKey) -> Result<Self, Self::Error> {
        let Encoded(content) = &export.content;
        if content.len() > MAX_CONTENT_LEN {
            return Err(Reason::ContentTooLarge.into());
        }
        let bytes = Field::Content.decode(content)?;
        let credential = Credential::open(&bytes)?;
        let key = ImportedEs256Key::try_from(&credential)?;
        credential.check_extensions()?;
        if !export.rp_id.is_empty() && !export.rp_id.eq_ignore_ascii_case(credential.rp_id()) {
            return Err(Reason::RpIdMismatch.into());
        }
        if Field::CredentialId
            .decode(&export.credential_id)?
            .as_slice()
            != credential.credential_id()
        {
            return Err(Reason::CredentialIdMismatch.into());
        }
        let user_handle = credential.user_handle()?;
        if !export.user_handle.is_empty()
            && Field::UserHandle.decode(&export.user_handle)?.as_slice() != user_handle
        {
            return Err(Reason::UserHandleMismatch.into());
        }
        if !export.user_id.is_empty()
            && Field::UserId.decode(&export.user_id)?.as_slice() != user_handle
        {
            return Err(Reason::UserIdMismatch.into());
        }
        PasskeySecret::try_from(PasskeyImport {
            rp_id: credential.rp_id(),
            rp_name: &export.rp_name,
            credential_id: &URL_SAFE_NO_PAD.encode(credential.credential_id()),
            user_handle: &URL_SAFE_NO_PAD.encode(user_handle),
            user_name: &export.user_name,
            user_display_name: &export.user_display_name,
            key,
            signature_count: credential.signature_count(),
        })
        .map(Self::Passkey)
        .map_err(ProtonPasskeyRejection::from)
    }
}

#[cfg(test)]
mod tests {
    use crate::{
        LoginSecret, PasskeyRecordField, ProtonPassImportInput, ProtonPassImportPlan,
        ProtonPassMessagePackFailure as Failure, ProtonPassPasskeyAlgorithm as Algorithm,
        ProtonPassPasskeyCurve as Curve, ProtonPassPasskeyField as Field,
        ProtonPassPasskeyKeyParameter as Parameter, ProtonPassPasskeyKeyType as KeyType,
        ProtonPassPasskeyMember as Member, ProtonPassPasskeySkip,
        ProtonPassPasskeySkipReason as Reason, SecretValue,
    };
    use anyhow::Context as _;
    use base64::{
        Engine as _,
        engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    };
    use p256::{SecretKey, elliptic_curve::sec1::ToSec1Point};
    use serde_json::{Value, json};

    const CREDENTIAL_ID: [u8; 16] = [0xfb; 16];
    const USER_HANDLE: [u8; 16] = [0xfc; 16];

    /// A passkey shaped like the current upstream writers: proton-pass-common
    /// `ProtonPassKey` from passkey-rs `new_ec2_priv_key(..).algorithm(ES256)`
    /// inside `SerializedPassKey { c, v }`, and `WebClients` `sanitizePasskey`.
    struct UpstreamPasskey {
        credential: Value,
        version: u8,
        entry: Value,
    }

    enum FixtureField<'a> {
        Credential(&'a str),
        Export(&'a str),
    }

    struct FixtureEdit<'a> {
        passkey: UpstreamPasskey,
        field: FixtureField<'a>,
    }

    impl FixtureEdit<'_> {
        fn set(mut self, value: Value) -> anyhow::Result<UpstreamPasskey> {
            let field = match self.field {
                FixtureField::Credential(pointer) => self.passkey.credential.pointer_mut(pointer),
                FixtureField::Export(member) => self.passkey.entry.get_mut(member),
            };
            *field.context("missing passkey fixture field")? = value;
            Ok(self.passkey)
        }
    }

    impl UpstreamPasskey {
        fn new() -> anyhow::Result<Self> {
            let point = SecretKey::from_slice(&[7; 32])?
                .public_key()
                .to_sec1_point(false);
            let x = point.x().context("missing x")?.to_vec();
            let y = point.y().context("missing y")?.to_vec();
            // proton-pass-common `ProtonInteger::from(i128)`.
            let crv = 1_i128.to_le_bytes();
            let int = |label: i64| json!({"t":"int","c":label});
            Ok(Self {
                credential: json!({
                    "key": {
                        "kty": {"t":"assign","c":"EC2"},
                        "kid": [],
                        "alg": {"t":"assign","c":"ES256"},
                        "kops": [],
                        "biv": [],
                        "par": [
                            [int(-1), {"t":"int","c":{"inner":crv}}],
                            [int(-2), {"t":"bytes","c":x}],
                            [int(-3), {"t":"bytes","c":y}],
                            [int(-4), {"t":"bytes","c":([7_u8; 32].to_vec())}],
                        ],
                    },
                    "cid": CREDENTIAL_ID,
                    "rid": "example.com",
                    "uhd": USER_HANDLE,
                    "cnt": null,
                    "ext": {"hmac_secret": null},
                    "udn": "Alice",
                    "un": "alice@example.com",
                }),
                version: 1,
                entry: json!({
                    "keyId": URL_SAFE_NO_PAD.encode(CREDENTIAL_ID),
                    "domain": "login.example.com",
                    "rpId": "example.com",
                    "rpName": "Example",
                    "userName": "alice@example.com",
                    "userDisplayName": "Alice",
                    "userId": STANDARD.encode(USER_HANDLE),
                    "createTime": 1_760_000_000,
                    "note": "",
                    "credentialId": STANDARD.encode(CREDENTIAL_ID),
                    "userHandle": STANDARD.encode(USER_HANDLE),
                    "creationData": {
                        "osName": "Firefox", "osVersion": "140",
                        "deviceName": "", "appVersion": "pass-extension@1.40.0",
                    },
                }),
            })
        }

        fn credential(self, pointer: &str) -> FixtureEdit<'_> {
            FixtureEdit {
                passkey: self,
                field: FixtureField::Credential(pointer),
            }
        }

        fn without(mut self, member: &str) -> anyhow::Result<Self> {
            self.credential
                .as_object_mut()
                .context("credential is a map")?
                .remove(member)
                .context("missing credential member")?;
            Ok(self)
        }

        fn edited(mut self, edit: impl FnOnce(&mut Value) -> Option<()>) -> anyhow::Result<Self> {
            edit(&mut self.credential).context("credential edit did not apply")?;
            Ok(self)
        }

        fn export(self, member: &str) -> FixtureEdit<'_> {
            FixtureEdit {
                passkey: self,
                field: FixtureField::Export(member),
            }
        }

        fn entry(mut self) -> anyhow::Result<Value> {
            let content = rmp_serde::to_vec_named(&json!({
                "c": rmp_serde::to_vec_named(&self.credential)?,
                "v": self.version,
            }))?;
            self.entry
                .as_object_mut()
                .context("entry is a map")?
                .insert("content".to_owned(), json!(STANDARD.encode(content)));
            Ok(self.entry)
        }

        fn plan(entries: &[Value]) -> anyhow::Result<ProtonPassImportPlan> {
            let bytes = serde_json::to_vec(&json!({"vaults":{"a":{"items":[{"data":{
                "type":"login",
                "content":{"passkeys":entries},
            }}]}}}))?;
            Ok(ProtonPassImportInput::from(bytes.as_slice()).plan()?)
        }

        fn assert_skipped(cases: impl IntoIterator<Item = (Value, Reason)>) -> anyhow::Result<()> {
            for (entry, reason) in cases {
                Self::plan(&[entry])?.assert_only_skip(reason);
            }
            Ok(())
        }
    }

    impl ProtonPassImportPlan {
        fn assert_only_skip(&self, reason: Reason) {
            assert!(self.items.is_empty(), "{reason:?} imported");
            assert_eq!(
                self.passkey_skips.counts().collect::<Vec<_>>(),
                [ProtonPassPasskeySkip {
                    reason,
                    count: 1.into()
                }]
            );
            assert_eq!(self.skipped_unsupported, 1.into());
        }
    }

    #[test]
    fn current_web_export_imports_with_canonical_ids() -> anyhow::Result<()> {
        let entry = UpstreamPasskey::new()?
            .export("note")
            .set(json!(""))?
            .entry()?;
        let mut future = entry.clone();
        future
            .as_object_mut()
            .context("entry is a map")?
            .insert("futureField".to_owned(), json!({"nested": true}));
        for entry in [entry, future] {
            let plan = UpstreamPasskey::plan(&[entry])?;
            let [SecretValue::Passkey(passkey)] = plan.items.as_slice() else {
                anyhow::bail!("expected only the passkey")
            };
            assert_eq!(passkey.rp_id, "example.com");
            assert_eq!(passkey.credential_id, URL_SAFE_NO_PAD.encode(CREDENTIAL_ID));
            assert_eq!(passkey.user_handle, URL_SAFE_NO_PAD.encode(USER_HANDLE));
            assert_eq!(passkey.user_display_name, "Alice");
            assert_eq!(u32::from(passkey.signature_count), 0);
            assert!(plan.passkey_skips.is_empty());
            assert_eq!(plan.skipped_unsupported, 0.into());
        }
        Ok(())
    }

    #[test]
    fn upstream_shape_variants_are_accepted() -> anyhow::Result<()> {
        let base = UpstreamPasskey::new;
        let url_safe = |bytes: [u8; 16]| json!(URL_SAFE_NO_PAD.encode(bytes));
        let variants = [
            // rp.id omitted by the site: generate.rs `rp_id: Option`, utils.ts `rp_id!`.
            base()?.export("rpId").set(json!(""))?,
            base()?.export("rpId").set(json!("EXAMPLE.com"))?,
            base()?
                .export("credentialId")
                .set(url_safe(CREDENTIAL_ID))?
                .export("userHandle")
                .set(url_safe(USER_HANDLE))?
                .export("userId")
                .set(url_safe(USER_HANDLE))?,
            base()?.export("userId").set(json!(""))?,
            base()?.credential("/key/alg/c").set(json!("ESP256"))?,
            // Restored to ES256 by passkey_handling.rs `repair_key`.
            base()?.credential("/key/alg/c").set(json!("Reserved"))?,
            // Format before PRF support (2025-10): no ext, un or udn.
            base()?.without("ext")?.without("un")?.without("udn")?,
            base()?
                .credential("/key/kid")
                .set(json!([1, 2, 3]))?
                .credential("/key/kops")
                .set(json!([{"t":"assign","c":"Sign"}, {"t":"txt","c":"x"}]))?,
            base()?.edited(|credential| {
                credential.as_object_mut()?.insert(
                    "future".to_owned(),
                    json!({"t":"tag","c":[54, {"t":"bool","c":true}]}),
                );
                Some(())
            })?,
            base()?.edited(|credential| {
                let parameters = credential.pointer_mut("/key/par")?.as_array_mut()?;
                parameters.reverse();
                parameters.push(json!([{"t":"txt","c":"label"}, {"t":"null"}]));
                parameters.push(json!([{"t":"int","c":5}, {"t":"float","c":1.5}]));
                Some(())
            })?,
        ];
        for variant in variants {
            let plan = UpstreamPasskey::plan(&[variant.entry()?])?;
            assert!(
                matches!(plan.items.as_slice(), [SecretValue::Passkey(_)]),
                "{:?}",
                plan.passkey_skips
            );
        }
        let counted =
            UpstreamPasskey::plan(&[base()?.credential("/cnt").set(json!(7))?.entry()?])?;
        let [SecretValue::Passkey(passkey)] = counted.items.as_slice() else {
            anyhow::bail!("expected the counted passkey")
        };
        assert_eq!(u32::from(passkey.signature_count), 7);
        Ok(())
    }

    #[test]
    fn checked_in_e2e_fixture_still_imports() -> anyhow::Result<()> {
        let key: Value =
            serde_json::from_str(include_str!("../../fixtures/synthetic_proton_passkey.json"))?;
        let plan = UpstreamPasskey::plan(&[key])?;
        assert!(matches!(plan.items.as_slice(), [SecretValue::Passkey(_)]));
        Ok(())
    }

    #[test]
    fn nested_messagepack_keeps_depth_failure_until_the_report_counts_it() -> anyhow::Result<()> {
        use rmp_serde::decode::Error as DecodeError;
        use std::error::Error;

        // One unknown member with nested single-element arrays exercises
        // the decoder's limit even when the member would be ignored.
        let mut nested = vec![0x81, 0xa1, b'x'];
        nested.extend([0x91; 12]);
        nested.push(0xc0);
        let envelope = rmp_serde::to_vec_named(&json!({"v": 1, "c": &nested}))?;
        for (bytes, expected) in [
            (&nested, Reason::EnvelopeDecode(Failure::DepthLimit)),
            (&envelope, Reason::CredentialDecode(Failure::DepthLimit)),
        ] {
            let entry = json!({"content": STANDARD.encode(bytes)});
            let key: super::ExportedKey = serde_json::from_value(entry.clone())?;
            let Err(rejection) = SecretValue::try_from(key) else {
                anyhow::bail!("overly nested MessagePack was accepted");
            };
            assert!(matches!(
                rejection
                    .source()
                    .and_then(Error::source)
                    .and_then(<dyn Error>::downcast_ref::<DecodeError>),
                Some(DecodeError::DepthLimitExceeded)
            ));
            UpstreamPasskey::assert_skipped([(entry, expected)])?;
        }
        Ok(())
    }

    #[test]
    fn export_and_binding_skip_reasons_are_reported() -> anyhow::Result<()> {
        let base = UpstreamPasskey::new;
        let content = |content: String| -> anyhow::Result<Value> {
            let mut entry = base()?.entry()?;
            *entry.get_mut("content").context("missing content")? = json!(content);
            Ok(entry)
        };
        let packed = |value: Value| -> anyhow::Result<String> {
            Ok(STANDARD.encode(rmp_serde::to_vec_named(&value)?))
        };
        let mut wrong_version = base()?;
        wrong_version.version = 2;
        for malformed in [json!({}), json!({"rpId":"example.com"})] {
            UpstreamPasskey::plan(&[malformed])?.assert_only_skip(Reason::MalformedEntry);
        }
        let cases = [
            (content("a".repeat(25 * 1024))?, Reason::ContentTooLarge),
            (
                content("not base64!".to_owned())?,
                Reason::Base64(Field::Content),
            ),
            (
                content(packed(json!({"c": []}))?)?,
                Reason::EnvelopeDecode(Failure::MissingMember(Member::V)),
            ),
            (wrong_version.entry()?, Reason::EnvelopeVersion(2.into())),
            (
                base()?.without("cid")?.entry()?,
                Reason::CredentialDecode(Failure::MissingMember(Member::Cid)),
            ),
            (
                base()?
                    .export("rpId")
                    .set(json!("other.example"))?
                    .entry()?,
                Reason::RpIdMismatch,
            ),
            (
                base()?.export("credentialId").set(json!("%%%"))?.entry()?,
                Reason::Base64(Field::CredentialId),
            ),
            (
                base()?
                    .export("credentialId")
                    .set(json!(STANDARD.encode([1; 16])))?
                    .entry()?,
                Reason::CredentialIdMismatch,
            ),
            (
                base()?
                    .export("userHandle")
                    .set(json!(STANDARD.encode([1; 16])))?
                    .entry()?,
                Reason::UserHandleMismatch,
            ),
            (
                base()?
                    .export("userId")
                    .set(json!(STANDARD.encode([1; 16])))?
                    .entry()?,
                Reason::UserIdMismatch,
            ),
            (
                base()?
                    .credential("/uhd")
                    .set(Value::Null)?
                    .export("userHandle")
                    .set(json!(""))?
                    .entry()?,
                Reason::MissingUserHandle,
            ),
        ];
        UpstreamPasskey::assert_skipped(cases)
    }

    #[test]
    fn only_an_explicit_assigned_sign_operation_authorizes_a_restricted_key() -> anyhow::Result<()>
    {
        let restricted = |operations| {
            UpstreamPasskey::new()?
                .credential("/key/kops")
                .set(operations)?
                .entry()
        };
        UpstreamPasskey::assert_skipped([
            (
                restricted(json!([{"t":"assign","c":"Verify"}]))?,
                Reason::SigningNotPermitted,
            ),
            (
                restricted(json!([{"t":"txt","c":"Sign"}]))?,
                Reason::SigningNotPermitted,
            ),
            (restricted(Value::Null)?, Reason::InvalidKeyOperations),
            (
                restricted(json!([{"t":"assign","c":{"Sign":null}}]))?,
                Reason::InvalidKeyOperations,
            ),
            (
                restricted(json!([{"t":"assign","c":"Sign"}, {"t":"assign","c":1}]))?,
                Reason::InvalidKeyOperations,
            ),
            (
                restricted(json!([{"t":"assign","c":"Sign"}, {"t":"assign","c":"Sign"}]))?,
                Reason::InvalidKeyOperations,
            ),
        ])?;
        let unrestricted = UpstreamPasskey::new()?
            .edited(|credential| {
                credential.get_mut("key")?.as_object_mut()?.remove("kops")?;
                Some(())
            })?
            .entry()?;
        let plan = UpstreamPasskey::plan(&[unrestricted])?;
        assert!(matches!(plan.items.as_slice(), [SecretValue::Passkey(_)]));
        Ok(())
    }

    #[test]
    fn key_skip_reasons_are_reported() -> anyhow::Result<()> {
        let base = UpstreamPasskey::new;
        let wrong_curve = 2_i128.to_le_bytes();
        let cases = [
            (
                base()?
                    .credential("/key/kty/c")
                    .set(json!("OKP"))?
                    .entry()?,
                Reason::KeyType(KeyType::Okp),
            ),
            (
                base()?
                    .credential("/key/kty")
                    .set(json!({"t":"txt","c":"custom"}))?
                    .entry()?,
                Reason::KeyType(KeyType::Text),
            ),
            (
                base()?
                    .credential("/key/alg/c")
                    .set(json!("EdDSA"))?
                    .entry()?,
                Reason::Algorithm(Algorithm::EdDsa),
            ),
            (
                base()?.credential("/key/alg").set(Value::Null)?.entry()?,
                Reason::Algorithm(Algorithm::Absent),
            ),
            (
                base()?
                    .credential("/key/par/0/1/c/inner")
                    .set(json!(wrong_curve))?
                    .entry()?,
                Reason::Curve(Curve::P384),
            ),
            (
                base()?
                    .credential("/key/par/3/0/c")
                    .set(json!(-5))?
                    .entry()?,
                Reason::MissingKeyParameter(Parameter::D),
            ),
            (
                base()?
                    .credential("/key/par/1/1")
                    .set(json!({"t":"int","c":{"inner":[1]}}))?
                    .entry()?,
                Reason::InvalidKeyParameter(Parameter::X),
            ),
            (
                base()?
                    .credential("/key/par/2/0/c")
                    .set(json!(-2))?
                    .entry()?,
                Reason::InvalidKeyParameter(Parameter::X),
            ),
            (
                base()?.credential("/cnt").set(json!(u32::MAX))?.entry()?,
                Reason::CounterExhausted,
            ),
            (
                base()?
                    .credential("/key/par/1/1/c")
                    .set(json!(([0_u8; 32].to_vec())))?
                    .entry()?,
                Reason::InvalidKey,
            ),
            (
                base()?
                    .credential("/key/par/0/1")
                    .set(json!({"t":"bytes","c":[1]}))?
                    .entry()?,
                Reason::InvalidKeyParameter(Parameter::Crv),
            ),
        ];
        UpstreamPasskey::assert_skipped(cases)
    }

    #[test]
    fn extension_and_record_skip_reasons_are_reported() -> anyhow::Result<()> {
        let base = UpstreamPasskey::new;
        let prf = json!({"hmac_secret":{"cred_with_uv":[1, 2, 3, 4], "cred_without_uv":null}});
        let cases = [
            (
                base()?.credential("/ext").set(prf)?.entry()?,
                Reason::PrfState,
            ),
            (
                base()?
                    .credential("/ext")
                    .set(json!({"hmac_secret": null, "cred_protect": 2}))?
                    .entry()?,
                Reason::UnsupportedExtension,
            ),
            (
                base()?
                    .credential("/ext")
                    .set(json!({"cred_protect": null}))?
                    .entry()?,
                Reason::UnsupportedExtension,
            ),
            (
                base()?.export("userDisplayName").set(json!(""))?.entry()?,
                Reason::InvalidRecord(PasskeyRecordField::UserDisplayName),
            ),
            (
                base()?
                    .credential("/rid")
                    .set(json!("intranet"))?
                    .export("rpId")
                    .set(json!("intranet"))?
                    .entry()?,
                Reason::InvalidRecord(PasskeyRecordField::RpId),
            ),
        ];
        UpstreamPasskey::assert_skipped(cases)
    }

    #[test]
    fn per_reason_counts_reach_the_plan() -> anyhow::Result<()> {
        let base = UpstreamPasskey::new;
        let prf =
            json!({"hmac_secret":{"cred_with_uv":([9_u8; 32].to_vec()), "cred_without_uv":null}});
        let plan = UpstreamPasskey::plan(&[
            base()?.credential("/ext").set(prf.clone())?.entry()?,
            base()?.entry()?,
            base()?
                .credential("/key/kty/c")
                .set(json!("OKP"))?
                .entry()?,
            json!(42),
            base()?.credential("/ext").set(prf)?.entry()?,
        ])?;
        assert!(matches!(plan.items.as_slice(), [SecretValue::Passkey(_)]));
        assert_eq!(
            plan.passkey_skips.counts().collect::<Vec<_>>(),
            [
                ProtonPassPasskeySkip {
                    reason: Reason::MalformedEntry,
                    count: 1.into()
                },
                ProtonPassPasskeySkip {
                    reason: Reason::KeyType(KeyType::Okp),
                    count: 1.into()
                },
                ProtonPassPasskeySkip {
                    reason: Reason::PrfState,
                    count: 2.into()
                },
            ]
        );
        assert_eq!(plan.passkey_skips.total(), 4.into());
        assert_eq!(plan.skipped_unsupported, 4.into());
        Ok(())
    }

    #[test]
    fn skipped_passkeys_leave_siblings_and_totp_intact() -> anyhow::Result<()> {
        let bytes = serde_json::to_vec(&json!({"vaults":{"a":{"items":[{"data":{
            "type":"login",
            "content":{"totpUri":"otpauth://totp/synthetic", "passkeys":[
                UpstreamPasskey::new()?.entry()?,
                UpstreamPasskey::new()?.credential("/key/alg/c").set(json!("ES384"))?.entry()?,
            ]},
        }}]}}}))?;
        let plan = ProtonPassImportInput::from(bytes.as_slice()).plan()?;
        let [login, SecretValue::Passkey(_)] = plan.items.as_slice() else {
            anyhow::bail!("expected the login and the supported key")
        };
        assert_eq!(
            login,
            &SecretValue::Login(LoginSecret {
                website_url: String::new(),
                username: String::new(),
                password: String::new(),
                notes: "## Proton Pass\n- totp: otpauth://totp/synthetic".to_owned(),
            })
        );
        assert_eq!(
            plan.passkey_skips.counts().collect::<Vec<_>>(),
            [ProtonPassPasskeySkip {
                reason: Reason::Algorithm(Algorithm::Es384),
                count: 1.into()
            }]
        );
        Ok(())
    }

    #[test]
    fn rejected_fields_keep_login_metadata_after_a_malformed_passkey() -> anyhow::Result<()> {
        let bytes =
            serde_json::to_vec(&json!({"vaults":{"a":{"name":"Personal","items":[{"data":{
                "type":"login",
                "metadata":{"name":"Site"},
                "content":{"urls":["https://example.com"],"passkeys":[{}]},
                "extraFields":[{"type":"text","data":[1]}]
            }}]}}}))?;
        let plan = ProtonPassImportInput::from(bytes.as_slice()).plan()?;
        let expected = SecretValue::Login(LoginSecret {
            website_url: "https://example.com".to_owned(),
            username: String::new(),
            password: String::new(),
            notes: "## Proton Pass\n- name: Site\n- vault: Personal".to_owned(),
        });
        assert_eq!(plan.items, [expected]);
        assert_eq!(plan.source_count, 1.into());
        assert!(plan.passkey_skips.counts().eq([ProtonPassPasskeySkip {
            reason: Reason::MalformedEntry,
            count: 1.into(),
        }]));
        assert_eq!(plan.skipped_unsupported, 1.into());
        Ok(())
    }

    #[test]
    fn excluded_fields_keep_the_login_alongside_a_supported_passkey() -> anyhow::Result<()> {
        let bytes = serde_json::to_vec(&json!({"vaults":{"a":{"items":[{"data":{
            "type":"login",
            "content":{"itemUsername":" alice@example.com ", "passkeys":[UpstreamPasskey::new()?.entry()?]},
            "extraFields":[
                {"type":"text","data":{"content":" "}},
                {"type":"unknown","data":{"content":"ignored"}},
                {"type":"text","data":{"content":true}}
            ]
        }}]}}}))?;
        let plan = ProtonPassImportInput::from(bytes.as_slice()).plan()?;
        let expected = SecretValue::Login(LoginSecret {
            website_url: String::new(),
            username: "alice@example.com".to_owned(),
            password: String::new(),
            notes: String::new(),
        });
        assert!(
            matches!(plan.items.as_slice(), [login, SecretValue::Passkey(_)] if login == &expected)
        );
        assert_eq!(plan.source_count, 1.into());
        assert!(plan.passkey_skips.is_empty());
        assert_eq!(plan.skipped_unsupported, 0.into());
        Ok(())
    }

    #[test]
    fn admitted_field_keeps_one_login_alongside_supported_passkeys() -> anyhow::Result<()> {
        let bytes = serde_json::to_vec(&json!({"vaults":{"a":{"items":[{"data":{
            "type":"login",
            "content":{"passkeys":[{}, UpstreamPasskey::new()?.entry()?]},
            "extraFields":[
                {"type":"text","data":[1]},
                {"type":"text","data":{"content":"  kept  "}}
            ]
        }}]}}}))?;
        let plan = ProtonPassImportInput::from(bytes.as_slice()).plan()?;
        let [login, SecretValue::Passkey(_)] = plan.items.as_slice() else {
            anyhow::bail!("expected one login followed by one passkey")
        };
        assert_eq!(
            login,
            &SecretValue::Login(LoginSecret {
                website_url: String::new(),
                username: String::new(),
                password: String::new(),
                notes: "## Proton Pass\n- field[2]:   kept  ".to_owned(),
            })
        );
        assert_eq!(plan.source_count, 1.into());
        assert_eq!(
            plan.passkey_skips.counts().collect::<Vec<_>>(),
            [ProtonPassPasskeySkip {
                reason: Reason::MalformedEntry,
                count: 1.into(),
            }]
        );
        assert_eq!(plan.skipped_unsupported, 1.into());
        Ok(())
    }
}
