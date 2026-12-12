//! A Serde conversion can introduce a durable enum absent from the model's fields.
//! Match its declared type to a compiler-resolved concrete conversion implementation.
use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;
use syn::{Expr, Lit, Meta, Token, parse::Parser, punctuated::Punctuated};

use super::{Result, document::Link, err};

#[derive(Default)]
pub(super) struct Conversions(BTreeMap<(String, String, String), BTreeSet<Link>>);

fn spelling(ty: &Value, short: bool) -> Option<String> {
    if let Some(primitive) = ty["primitive"].as_str() {
        return Some(primitive.to_owned());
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
        operation: &str,
        input: &Value,
        canonical: &Value,
        links: BTreeSet<Link>,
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
                .entry((owner.into(), operation.into(), name))
                .or_default()
                .extend(links.iter().cloned());
        }
    }

    pub(super) fn links(&self, owner: &str, attrs: &Value) -> Result<BTreeSet<Link>> {
        let mut links = BTreeSet::new();
        for text in attrs
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let parsed = syn::Attribute::parse_outer
                .parse_str(text)
                .map_err(|e| err(e.to_string()))?;
            for attr in parsed {
                let args = attr
                    .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                    .map_err(|e| err(e.to_string()))?;
                for arg in args {
                    let Meta::NameValue(pair) = arg else {
                        continue;
                    };
                    let Some(operation) = pair.path.get_ident().map(ToString::to_string) else {
                        continue;
                    };
                    if !matches!(operation.as_str(), "from" | "try_from" | "into") {
                        continue;
                    }
                    let Expr::Lit(lit) = pair.value else {
                        return Err(err("expected Serde wire type literal"));
                    };
                    let Lit::Str(ty) = lit.lit else {
                        return Err(err("expected Serde wire type name"));
                    };
                    let name = ty.value().split_whitespace().collect::<String>();
                    let resolved=self.0.get(&(owner.into(),operation.clone(),name.clone())).ok_or_else(||err(format!("unresolved Serde {operation} wire type {name} in {owner}; require a compiler-resolved conversion")))?;
                    links.extend(resolved.iter().cloned());
                }
            }
        }
        Ok(links)
    }
}
