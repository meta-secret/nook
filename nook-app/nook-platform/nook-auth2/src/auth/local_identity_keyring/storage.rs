//! Released keyrings have a numeric header. New records store the tagged family.
use serde::de::Error;
use serde_json::{Map, Value};

use super::{
    LocalIdentityKeyringV1, LocalIdentityKeyringV2, LocalIdentityKeyringVersions, VersionFamily,
    Versioned,
};

impl LocalIdentityKeyringV2 {
    /// Only persist validated keys, with the family variant as the sole version tag.
    pub fn encode(&self) -> serde_json::Result<String> {
        self.validate()
            .map_err(|_| serde_json::Error::custom("invalid local identity keyring"))?;
        serde_json::to_string(&LocalIdentityKeyringVersions::V2(self.clone()))
    }

    /// Serde derives accept positional structs and numeric enum indices. Inspect
    /// only the required object boundaries, then decode the original bytes so
    /// that duplicate fields remain visible to the derived types.
    pub fn decode(raw: &str) -> serde_json::Result<Self> {
        let invalid = || serde_json::Error::custom("invalid local identity keyring");
        let fields: Map<String, Value> = serde_json::from_str(raw)?;
        let keyring = match fields.get("version") {
            Some(Value::Number(version))
                if version.as_u64() == Some(u64::from(LocalIdentityKeyringV1::VERSION.get()))
                    && fields.len() == 2 =>
            {
                let entries = fields
                    .get("entries")
                    .and_then(Value::as_array)
                    .ok_or_else(invalid)?;
                for entry in entries {
                    entry
                        .get("wrappedAppKey")
                        .and_then(|record| record.get("protection"))
                        .and_then(Value::as_str)
                        .ok_or_else(invalid)?;
                }
                LocalIdentityKeyringVersions::V1(serde_json::from_str(raw)?)
            }
            Some(Value::String(_)) => {
                let entries = fields
                    .get("data")
                    .and_then(|data| data.get("entries"))
                    .and_then(Value::as_array)
                    .ok_or_else(invalid)?;
                for entry in entries {
                    let key = entry.get("wrappedAppKey").ok_or_else(invalid)?;
                    key.get("version")
                        .and_then(Value::as_str)
                        .ok_or_else(invalid)?;
                    key.get("data")
                        .and_then(|record| record.get("protection"))
                        .and_then(Value::as_str)
                        .ok_or_else(invalid)?;
                }
                match serde_json::from_str(raw)? {
                    LocalIdentityKeyringVersions::V1(_) => return Err(invalid()),
                    current @ LocalIdentityKeyringVersions::V2(_) => current,
                }
            }
            _ => return Err(invalid()),
        };
        let current = keyring.curr();
        current.validate().map_err(|_| invalid())?;
        Ok(current)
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
        let current = LocalIdentityKeyring::decode(&v1)?;
        assert_eq!(
            current.encode()?,
            r#"{"version":"V2","data":{"entries":[]}}"#
        );
        assert_eq!(LocalIdentityKeyring::decode(&current.encode()?)?, current);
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
            assert!(LocalIdentityKeyring::decode(invalid).is_err());
        }
    }
}
