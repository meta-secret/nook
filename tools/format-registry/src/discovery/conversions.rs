//! A Serde conversion can introduce a durable enum absent from the model's fields.
//! Match its declared type to a compiler-resolved concrete conversion implementation.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use syn::{Expr, Lit, Meta, Token, parse::Parser, punctuated::Punctuated};

use super::{DiscoveryError, Result};

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd, strum::EnumString, strum::Display)]
#[strum(serialize_all = "snake_case")]
pub(super) enum Conversion {
    From,
    TryFrom,
    Into,
}

#[derive(Default)]
pub(super) struct Conversions(BTreeMap<(String, Conversion, String), BTreeSet<String>>);

fn spelling(ty: &Value, short: bool) -> Option<String> {
    if let Some(primitive) = ty["primitive"].as_str() {
        return Some(primitive.to_owned());
    }
    // A derived IntoStaticStr conversion targets a primitive reference,
    // outside rustdoc's resolved_path table. Match its exact lifetime and type.
    if let Some(reference) = ty.get("borrowed_ref") {
        return (reference["lifetime"] == "'static"
            && reference["is_mutable"] == false
            && reference["type"]["primitive"] == "str")
            .then(|| "&'staticstr".to_owned());
    }
    let path = ty.get("resolved_path").unwrap_or(ty);
    let name = path["path"].as_str()?;
    let name = if short {
        name.rsplit("::").next()?
    } else {
        name
    };
    if path["args"].is_null() {
        return Some(name.into());
    }
    let generic = path["args"]["angle_bracketed"]["args"]
        .as_array()?
        .iter()
        .map(|arg| spelling(&arg["type"], short))
        .collect::<Option<Vec<_>>>()?;
    Some(format!("{name}<{}>", generic.join(",")))
}
impl Conversions {
    pub(super) fn record(
        &mut self,
        owner: &Value,
        operation: Conversion,
        input: &Value,
        canonical: &Value,
        links: BTreeSet<String>,
    ) {
        let Some(owner) = owner["path"].as_str() else {
            return;
        };
        let candidates = [
            spelling(input, false),
            spelling(canonical, false),
            spelling(canonical, true),
            owner.rsplit_once("::").and_then(|(module, _)| {
                spelling(canonical, false)?
                    .strip_prefix(&format!("{module}::"))
                    .map(str::to_owned)
            }),
        ];
        for name in candidates.into_iter().flatten() {
            self.0
                .entry((owner.into(), operation, name))
                .or_default()
                .extend(links.iter().cloned());
        }
    }

    pub(super) fn links(&self, owner: &str, attrs: &Value) -> Result<BTreeSet<String>> {
        let mut links = BTreeSet::new();
        for text in attrs
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let parsed = syn::Attribute::parse_outer.parse_str(text)?;
            for attr in parsed {
                let args = attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)?;
                for arg in args {
                    let Meta::NameValue(pair) = arg else {
                        continue;
                    };
                    let Some(operation) = pair.path.get_ident().map(ToString::to_string) else {
                        continue;
                    };
                    let Ok(operation) = operation.parse::<Conversion>() else {
                        continue;
                    };
                    let Expr::Lit(lit) = pair.value else {
                        return Err(DiscoveryError::ExpectedWireLiteral);
                    };
                    let Lit::Str(ty) = lit.lit else {
                        return Err(DiscoveryError::ExpectedWireName);
                    };
                    let name = ty.value().split_whitespace().collect::<String>();
                    let resolved = self
                        .0
                        .get(&(owner.into(), operation, name.clone()))
                        .ok_or_else(|| DiscoveryError::UnresolvedConversion {
                            operation: operation.to_string(),
                            name: name.to_string(),
                            owner: owner.to_string(),
                        })?;
                    links.extend(resolved.iter().cloned());
                }
            }
        }
        Ok(links)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn static_string_conversion_requires_the_exact_compiler_reference() -> Result<()> {
        let owner = json!({"path":"fixture::Cipher","args":null});
        let attrs = json!([r#"#[serde(into = "&'static str")]"#]);
        let target = json!({"borrowed_ref":{
            "lifetime":"'static","is_mutable":false,"type":{"primitive":"str"}
        }});
        let mut conversions = Conversions::default();
        for (key, value) in [
            ("lifetime", json!("'a")),
            ("is_mutable", json!(true)),
            ("type", json!({"primitive":"u8"})),
        ] {
            let mut invalid = target.clone();
            invalid["borrowed_ref"][key] = value;
            conversions.record(
                &owner,
                Conversion::Into,
                &invalid,
                &invalid,
                BTreeSet::new(),
            );
        }
        assert!(conversions.links("fixture::Cipher", &attrs).is_err());
        conversions.record(&owner, Conversion::Into, &target, &target, BTreeSet::new());
        assert!(conversions.links("fixture::Cipher", &attrs)?.is_empty());
        Ok(())
    }
}
