//! Preserve the released descriptor spelling after checking the actual compiler
//! types and their wire conversions. No descriptor is read from the archive here.
use std::collections::BTreeSet;

use nook_auth2::WrappedDeviceIdentityV2;
use serde_json::{Value, json};

use super::document::{Graph, Shape, ShapeKind, array};
use super::{DiscoveryError, Result};

const PROTECTED: &str = "nook_auth2::auth::device_key_protection::protected_identity";
const SIGNING_KEY: &str = "nook_auth2::wire::metadata::DeviceSigningPublicKeyV1";
const STRING: &str = "alloc::string::String";
const SIGNING_CODEC: &str = r#"#[serde(try_from = "String", into = "String")]"#;
const PARAMETER_CODEC: &str = r#"#[serde(try_from = "String", into = "&'static str")]"#;

#[derive(Clone, Copy, strum::AsRefStr)]
enum Parameter {
    PasskeyKdf,
    DeviceCipher,
    WrappedDeviceMode,
}

impl Parameter {
    fn field(self) -> &'static str {
        match self {
            Self::PasskeyKdf => "kdf",
            Self::DeviceCipher => "cipher",
            Self::WrappedDeviceMode => "device_mode",
        }
    }

    fn path(self) -> String {
        format!("{PROTECTED}::{}", self.as_ref())
    }
}

impl Graph {
    // Check both directions of the compiler-resolved Serde conversion.
    fn derived(&self, path: &str, attr: &str, links: &[&str]) -> Result<&Shape> {
        let shape = self.shape(path)?;
        let attrs = &shape.definition["attrs"];
        if attrs != &json!([attr])
            || !self.serializers.contains(path)
            || !self.deserializers.contains(path)
            || self.handwritten.contains(path)
            || self.conversions.links(path, attrs)?
                != links
                    .iter()
                    .copied()
                    .map(String::from)
                    .collect::<BTreeSet<_>>()
        {
            return Err(DiscoveryError::ReleasedCodec {
                path: path.to_string(),
            });
        }
        Ok(shape)
    }

    pub(super) fn released_shapes(mut self) -> Result<Self> {
        use Parameter::{DeviceCipher, PasskeyKdf, WrappedDeviceMode};

        self.derived(SIGNING_KEY, SIGNING_CODEC, &[STRING])?;
        let wrapped = format!("{PROTECTED}::WrappedDeviceIdentityV2");
        self.derived(
            &wrapped,
            r#"#[serde(tag = "protection", rename_all = "kebab-case")]"#,
            &[],
        )?;
        check_protection_records()?;
        let Some(Ok(signing)) = self.shapes.get_mut(SIGNING_KEY) else {
            return Err(DiscoveryError::MissingReleasedKey { path: SIGNING_KEY });
        };
        signing.definition["attrs"] = json!([r#"#[serde(try_from = "String")]"#]);

        for (name, parameters) in [
            ("PasskeyDerivedDeviceIdentity", &[PasskeyKdf][..]),
            (
                "PasskeyWrappedLocalDeviceIdentity",
                &[PasskeyKdf, DeviceCipher, WrappedDeviceMode][..],
            ),
        ] {
            let path = format!("{PROTECTED}::{name}");
            self.derived(
                &path,
                r#"#[serde(rename_all = "camelCase", deny_unknown_fields)]"#,
                &[],
            )?;
            for parameter in parameters {
                let atom = self.derived(&parameter.path(), PARAMETER_CODEC, &[STRING])?;
                let [variant] = array(&atom.definition["variants"])?.as_slice() else {
                    return Err(DiscoveryError::ParameterCount);
                };
                if atom.kind != ShapeKind::Enum
                    || variant["body"]["style"] != "unit"
                    || !array(&variant["attrs"])?.is_empty()
                {
                    return Err(DiscoveryError::ParameterShape);
                }
            }
            let Some(Ok(shape)) = self.shapes.remove(&path) else {
                return Err(DiscoveryError::MissingReleasedRecord {
                    path: path.to_string(),
                });
            };
            self.shapes
                .insert(path, Ok(shape.released_record(parameters)?));
        }
        Ok(self)
    }
}

impl Shape {
    // V2 keeps the protection tag on the enum. Only verified parameter
    // codecs are represented by their wire scalar.
    fn released_record(mut self, parameters: &[Parameter]) -> Result<Self> {
        let fields = self.definition["body"]["fields"]
            .as_array_mut()
            .ok_or(DiscoveryError::MissingProtectionFields)?;
        if fields
            .first()
            .is_none_or(|field| field["name"] != "version")
            || fields.iter().any(|field| field["name"] == "protection")
        {
            return Err(DiscoveryError::ProtectionDiscriminator);
        }
        let scalar = json!({"path":STRING,"args":null});
        for parameter in parameters {
            let path = parameter.path();
            let field = fields
                .iter_mut()
                .find(|field| field["name"] == parameter.field())
                .ok_or_else(|| DiscoveryError::MissingProtectionField {
                    path: path.to_string(),
                })?;
            if field["ty"] != json!({"path":path,"args":null})
                || !array(&field["attrs"])?.is_empty()
                || !self.links.remove(&path)
            {
                return Err(DiscoveryError::ProtectionFieldType {
                    path: path.to_string(),
                });
            }
            field["ty"] = scalar.clone();
        }
        Ok(self)
    }
}

fn protection_records() -> [Value; 2] {
    // Public, synthetic field values exercise Serde only. No key is derived.
    let derived = json!({
        "version":3,"protection":"passkey-derived","kdf":"hkdf-sha256",
        "credentialId":"AQ","userHandle":"Ag","prfInput":"Aw"
    });
    let local = json!({
        "version":4,"protection":"passkey-wrapped-local","deviceMode":"anti-hacker",
        "credentialId":"AQ","userHandle":"Ag","prfInput":"Aw","kdf":"hkdf-sha256",
        "hkdfSalt":"BA","cipher":"aes-256-gcm","nonce":"BQ","ciphertext":"Bg"
    });
    [derived, local]
}

fn check_protection_records() -> Result<()> {
    for original in protection_records() {
        let record = serde_json::from_value::<WrappedDeviceIdentityV2>(original.clone())?;
        if serde_json::to_value(record)? != original {
            return Err(DiscoveryError::ProtectionFieldsChanged);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn released_protection_tags_survive_but_invalid_scalar_shapes_are_rejected() -> Result<()> {
        check_protection_records()?;
        for mut record in protection_records() {
            let token = record["kdf"]
                .as_str()
                .ok_or_else(|| DiscoveryError::MissingProtectionField { path: "kdf".into() })?;
            let object = json!({(token):null});
            for invalid in [object, json!("unknown"), Value::Null] {
                record["kdf"] = invalid;
                assert!(serde_json::from_value::<WrappedDeviceIdentityV2>(record.clone()).is_err());
            }
        }
        Ok(())
    }

    #[test]
    fn only_the_declared_passkey_scalar_slot_can_be_projected() -> Result<()> {
        let parameter = Parameter::PasskeyKdf;
        let shape = |ty: String| Shape {
            kind: ShapeKind::Struct,
            links: BTreeSet::from([ty.clone()]),
            definition: json!({
                "kind":"struct","name":"PasskeyDerivedDeviceIdentity","attrs":[],
                "body":{"style":"struct","fields":[
                    {"name":"version","attrs":[],"ty":{"primitive":"u32"}},
                    {"name":"kdf","attrs":[],"ty":{"path":ty,"args":null}}
                ]}
            }),
        };
        for invalid in [STRING.into(), Parameter::DeviceCipher.path()] {
            assert!(shape(invalid).released_record(&[parameter]).is_err());
        }
        let restored = shape(parameter.path()).released_record(&[parameter])?;
        let descriptor = super::super::serde_model::definition(&restored.definition)?;
        assert_eq!(descriptor["serdeNames"][1]["read"], "kdf");
        assert_eq!(descriptor["body"]["fields"][1]["ty"]["path"], STRING);
        Ok(())
    }
}
