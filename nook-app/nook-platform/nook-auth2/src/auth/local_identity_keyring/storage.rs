//! One compatibility boundary for the released numeric keyring and tagged records.
use serde::Deserialize;

use super::{
    LocalIdentityKeyringV1, LocalIdentityKeyringV2, LocalIdentityKeyringVersions, ObjectVersion,
    VersionFamily, Versioned,
};

/// An admitted current keyring. The storage caller owns the format and I/O.
#[derive(Deserialize)]
#[serde(try_from = "Input")]
pub struct StoredLocalIdentityKeyring(LocalIdentityKeyringV2);

impl From<StoredLocalIdentityKeyring> for LocalIdentityKeyringV2 {
    fn from(stored: StoredLocalIdentityKeyring) -> Self {
        let StoredLocalIdentityKeyring(keyring) = stored;
        keyring
    }
}

// The two layouts have disjoint root keys and version types. Require named
// objects and textual tags before the flattened record claims its fields.
// The shape checks reject extra root keys before flatten filters them out.
#[derive(Deserialize)]
#[serde(untagged)]
enum Input {
    Released {
        #[serde(flatten)]
        _shape: Released,
        #[serde(flatten)]
        keyring: LocalIdentityKeyringV1,
    },
    Tagged {
        #[serde(flatten)]
        _shape: Tagged<Rows>,
        #[serde(flatten)]
        keyring: LocalIdentityKeyringVersions,
    },
}

// Untagged struct variants require maps. Ordinary structs would also admit
// positional arrays, and buffered enum tags can otherwise be numeric indices.
// Only the actual family and payload derives interpret the field values.
#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Released {
    Object {
        #[serde(rename = "version")]
        _number: ObjectVersion,
        #[serde(rename = "entries")]
        _entries: Vec<Entry<Protection>>,
    },
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Tagged<T> {
    Object {
        #[serde(rename = "version")]
        _text: String,
        #[serde(rename = "data")]
        _data: T,
    },
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Rows {
    Object {
        #[serde(rename = "entries")]
        _entries: Vec<Entry<Tagged<Protection>>>,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Entry<T> {
    Object {
        #[serde(rename = "wrappedAppKey")]
        _key: T,
    },
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Protection {
    Object {
        #[serde(rename = "protection")]
        _text: String,
    },
}

#[derive(Debug, thiserror::Error)]
#[error("invalid local identity keyring")]
struct InvalidKeyring;

impl TryFrom<Input> for StoredLocalIdentityKeyring {
    type Error = InvalidKeyring;

    fn try_from(input: Input) -> Result<Self, Self::Error> {
        let family = match input {
            Input::Released { keyring, .. }
                if keyring.version == LocalIdentityKeyringV1::VERSION =>
            {
                LocalIdentityKeyringVersions::V1(keyring)
            }
            Input::Tagged {
                keyring: current @ LocalIdentityKeyringVersions::V2(_),
                ..
            } => current,
            Input::Released { .. }
            | Input::Tagged {
                keyring: LocalIdentityKeyringVersions::V1(_),
                ..
            } => return Err(InvalidKeyring),
        };
        let current = family.curr();
        current.validate().map_err(|_| InvalidKeyring)?;
        Ok(Self(current))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LocalIdentityKeyring;

    #[test]
    fn only_released_v1_has_a_numeric_header() -> serde_json::Result<()> {
        let historical = LocalIdentityKeyringV1 {
            version: LocalIdentityKeyringV1::VERSION,
            entries: Vec::new(),
        };
        let v1 = serde_json::to_string(&historical)?;
        assert_eq!(v1, r#"{"version":1,"entries":[]}"#);
        let stored: StoredLocalIdentityKeyring = serde_json::from_str(&v1)?;
        let current = LocalIdentityKeyring::from(stored);
        let encoded = serde_json::to_string(&LocalIdentityKeyringVersions::from(current))?;
        assert_eq!(encoded, r#"{"version":"V2","data":{"entries":[]}}"#);
        let reopened: StoredLocalIdentityKeyring = serde_json::from_str(&encoded)?;
        assert_eq!(
            LocalIdentityKeyring::from(reopened),
            LocalIdentityKeyring::empty()
        );
        Ok(())
    }

    #[test]
    fn keyring_rejects_unsupported_and_malformed_envelopes() {
        for invalid in [
            r#"{"version":99,"entries":[]}"#,
            r#"{"version":0,"entries":[]}"#,
            r#"{"version":-1,"entries":[]}"#,
            r#"{"version":4294967296,"entries":[]}"#,
            r#"{"version":"2","entries":[]}"#,
            r#"{"version":2,"entries":[]}"#,
            r#"{"version":1,"version":1,"entries":[]}"#,
            r#"{"version":1,"entries":[],"entries":[]}"#,
            r#"{"version":1,"entries":[],"extra":0}"#,
            r#"{"version":1,"entries":[],"data":{"entries":[]}}"#,
            r#"{"version":"V2","entries":[],"data":{"entries":[]}}"#,
            r#"{"version":1,"entries":[]} {}"#,
            r#"{"entries":[]}"#,
            r#"[1,[]]"#,
            r#"["V2",{"entries":[]}]"#,
            r#"{"version":1,"data":{"entries":[]}}"#,
            r#"{"version":"V1","data":{"version":1,"entries":[]}}"#,
            r#"{"version":"V3","data":{"entries":[]}}"#,
            r#"{"version":"2.0.0","data":{"entries":[]}}"#,
            r#"{"version":"V2","data":{"entries":[],"version":2}}"#,
            r#"{"version":"V2","data":[[]]}"#,
            r#"{"version":"V2","version":"V2","data":{"entries":[]}}"#,
            r#"{"data":{"entries":[]},"data":{"entries":[]},"version":"V2"}"#,
            r#"{"data":{"entries":[],"entries":[]},"version":"V2"}"#,
            r#"{"data":{"entries":[]},"version":"V2","extra":true}"#,
            r#"{"data":{"entries":[]},"version":"V2"} {}"#,
        ] {
            assert!(serde_json::from_str::<StoredLocalIdentityKeyring>(invalid).is_err());
        }
    }
}
