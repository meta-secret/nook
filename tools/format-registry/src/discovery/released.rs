//! Preserve the released descriptor spelling after checking the actual compiler
//! types and their wire conversions. No descriptor is read from the archive here.
use std::collections::BTreeSet;

use nook_auth2::WrappedDeviceIdentityV1;
use serde_json::{Value, json};

use super::document::{Graph, Shape, ShapeKind, array};
use super::{Result, err};

const PROTECTED: &str = "nook_auth2::auth::device_key_protection::protected_identity";
const SIGNING_KEY: &str = "nook_auth2::wire::metadata::DeviceSigningPublicKeyV1";
const STRING: &str = "alloc::string::String";
const SIGNING_CODEC: &str = r#"#[serde(try_from = "String", into = "String")]"#;
const PARAMETER_CODEC: &str = r#"#[serde(try_from = "String", into = "&'static str")]"#;

#[derive(Clone, Copy, strum::AsRefStr)]
enum Parameter {
    PasskeyKdf,
    PinKdf,
    DeviceCipher,
    WrappedDeviceMode,
}

impl Parameter {
    fn field(self) -> &'static str {
        match self {
            Self::PasskeyKdf | Self::PinKdf => "kdf",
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
            return Err(err(format!("unexpected released codec for {path}")));
        }
        Ok(shape)
    }

    pub(super) fn released_shapes(mut self) -> Result<Self> {
        use Parameter::{DeviceCipher, PasskeyKdf, PinKdf, WrappedDeviceMode};

        self.derived(SIGNING_KEY, SIGNING_CODEC, &[STRING])?;
        let wrapped = format!("{PROTECTED}::WrappedDeviceIdentityV1");
        self.derived(
            &wrapped,
            r#"#[serde(tag = "protection", rename_all = "kebab-case")]"#,
            &[],
        )?;
        check_protection_records()?;
        for (path, original) in [
            (SIGNING_KEY, r#"#[serde(try_from = "String")]"#),
            (wrapped.as_str(), "#[serde(untagged)]"),
        ] {
            let Some(Ok(shape)) = self.shapes.get_mut(path) else {
                return Err(err(format!("missing released type {path}")));
            };
            shape.definition["attrs"] = json!([original]);
        }

        for (name, parameters) in [
            ("PasskeyDerivedDeviceIdentity", &[PasskeyKdf][..]),
            (
                "PasskeyWrappedLocalDeviceIdentity",
                &[PasskeyKdf, DeviceCipher, WrappedDeviceMode][..],
            ),
            ("PinWrappedDeviceIdentity", &[PinKdf, DeviceCipher][..]),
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
                    return Err(err("expected a single protection parameter value"));
                };
                if atom.kind != ShapeKind::Enum
                    || variant["body"]["style"] != "unit"
                    || !array(&variant["attrs"])?.is_empty()
                {
                    return Err(err("expected a unit protection parameter"));
                }
            }
            let Some(Ok(shape)) = self.shapes.remove(&path) else {
                return Err(err(format!("missing released record {path}")));
            };
            self.shapes
                .insert(path, Ok(shape.released_record(parameters)?));
        }
        Ok(self)
    }
}

impl Shape {
    // The protection tag used to occupy the field after version. Only the
    // exact scalar slots validated above can reappear as the old String type.
    fn released_record(mut self, parameters: &[Parameter]) -> Result<Self> {
        let fields = self.definition["body"]["fields"]
            .as_array_mut()
            .ok_or_else(|| err("expected protection record fields"))?;
        if fields
            .first()
            .is_none_or(|field| field["name"] != "version")
            || fields.iter().any(|field| field["name"] == "protection")
        {
            return Err(err("unexpected protection discriminator layout"));
        }
        let scalar = json!({"path":STRING,"args":null});
        for parameter in parameters {
            let path = parameter.path();
            let field = fields
                .iter_mut()
                .find(|field| field["name"] == parameter.field())
                .ok_or_else(|| err(format!("missing protection field {path}")))?;
            if field["ty"] != json!({"path":path,"args":null})
                || !array(&field["attrs"])?.is_empty()
                || !self.links.remove(&path)
            {
                return Err(err(format!("expected protection field of type {path}")));
            }
            field["ty"] = scalar.clone();
        }
        fields.insert(1, json!({"name":"protection","attrs":[],"ty":scalar}));
        self.definition["attrs"] = json!([r#"#[serde(rename_all = "camelCase")]"#]);
        Ok(self)
    }
}

fn protection_records() -> [Value; 3] {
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
    let pin = json!({
        "version":2,"protection":"pin","kdf":"pbkdf2-sha256","iterations":600000,
        "salt":"BA","cipher":"aes-256-gcm","nonce":"BQ","ciphertext":"Bg"
    });
    [derived, local, pin]
}

fn check_protection_records() -> Result<()> {
    for original in protection_records() {
        let record = serde_json::from_value::<WrappedDeviceIdentityV1>(original.clone())?;
        if serde_json::to_value(record)? != original {
            return Err(err("the released protection fields changed"));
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
            let token = record["kdf"].as_str().ok_or_else(|| err("missing kdf"))?;
            let object = json!({(token):null});
            for invalid in [object, json!("unknown"), Value::Null] {
                record["kdf"] = invalid;
                assert!(serde_json::from_value::<WrappedDeviceIdentityV1>(record.clone()).is_err());
            }
        }
        Ok(())
    }

    #[test]
    fn only_the_declared_legacy_scalar_slot_can_be_projected() -> Result<()> {
        let parameter = Parameter::PinKdf;
        let shape = |ty: String| Shape {
            kind: ShapeKind::Struct,
            links: BTreeSet::from([ty.clone()]),
            definition: json!({
                "kind":"struct","name":"PinWrappedDeviceIdentity","attrs":[],
                "body":{"style":"struct","fields":[
                    {"name":"version","attrs":[],"ty":{"primitive":"u32"}},
                    {"name":"kdf","attrs":[],"ty":{"path":ty,"args":null}}
                ]}
            }),
        };
        for invalid in [STRING.into(), Parameter::PasskeyKdf.path()] {
            assert!(shape(invalid).released_record(&[parameter]).is_err());
        }
        let restored = shape(parameter.path()).released_record(&[parameter])?;
        let descriptor = super::super::serde_model::definition(&restored.definition)?;
        assert_eq!(descriptor["serdeNames"][1]["write"], "protection");
        assert_eq!(descriptor["serdeNames"][2]["read"], "kdf");
        assert_eq!(descriptor["body"]["fields"][2]["ty"]["path"], STRING);
        Ok(())
    }
}
