//! Read the selected checkout's IndexedDB names and control-row codec.
use std::collections::{BTreeMap, BTreeSet};

use heck::ToSnakeCase;
use serde::Serialize;
use serde_json::{Value, json};
use syn::{Arm, Expr, Fields, Item, Pat, Stmt, Token, parse_quote, punctuated::Punctuated};

use super::{
    Codec, CodecError, Method, Result, StaticNameError, literal, single_expression, variant_names,
};

#[derive(strum::EnumString)]
enum Casing {
    #[strum(serialize = "snake_case")]
    Snake,
    #[strum(serialize = "lowercase")]
    Lower,
}

/// Only unit variants with a single enum-wide naming rule are supported here.
#[derive(Serialize)]
#[serde(transparent)]
pub(super) struct StaticNames(BTreeMap<String, String>);

/// The declaration name used for both compiler lookup and codec diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq, strum::EnumString, strum::Display)]
pub enum StaticCodec {
    VaultGenerationStoreV1,
    Marker,
}

impl StaticCodec {
    pub(super) fn read(self, file: &syn::File) -> Result<StaticNames> {
        let unsupported = |source| CodecError::UnsupportedStaticNames {
            owner: self,
            source,
        };
        let model = file
            .items
            .iter()
            .find_map(|item| match item {
                Item::Enum(model) if model.ident.to_string().parse::<Self>() == Ok(self) => {
                    Some(model)
                }
                _ => None,
            })
            .ok_or_else(|| unsupported(StaticNameError::MissingEnum))?;
        let derives = model
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("derive"));
        let mut paths = Vec::new();
        for attr in derives {
            paths.extend(
                attr.parse_args_with(Punctuated::<syn::Path, Token![,]>::parse_terminated)?,
            );
        }
        let mut rules = model
            .attrs
            .iter()
            .filter(|attr| attr.path().is_ident("strum"));
        let rule = match (rules.next(), rules.next()) {
            (Some(rule), None) if paths.contains(&parse_quote!(strum::EnumString)) => {
                rule.parse_args::<syn::MetaNameValue>()?
            }
            _ => return Err(unsupported(StaticNameError::InvalidRule)),
        };
        let casing = match literal(&rule.value) {
            Some(value) if rule.path.is_ident("serialize_all") => value
                .parse::<Casing>()
                .map_err(|source| unsupported(source.into()))?,
            _ => return Err(unsupported(StaticNameError::InvalidRule)),
        };
        let mut names = BTreeMap::new();
        for variant in &model.variants {
            match &variant.fields {
                Fields::Unit if variant.attrs.iter().all(|attr| attr.path().is_ident("doc")) => {}
                _ => return Err(unsupported(StaticNameError::InvalidVariant)),
            }
            let name = variant.ident.to_string();
            // Use the same case transformation as strum_macros.
            let value = match casing {
                Casing::Lower => name.to_lowercase(),
                Casing::Snake => name.to_snake_case(),
            };
            names.insert(name, value);
        }
        Ok(StaticNames(names))
    }
}

impl StaticNames {
    /// The strings actually opened by IndexedDB must correspond one-to-one
    /// with the unit variants accepted by the store parser.
    pub(super) fn verify_stores(&self, storage: &syn::File) -> Result<()> {
        let unsupported = |source| CodecError::UnsupportedStaticNames {
            owner: StaticCodec::VaultGenerationStoreV1,
            source,
        };
        let mut declarations = storage.items.iter().filter_map(|item| match item {
            Item::Const(item) if item.ident == "PRODUCT_STORES" => Some(item.expr.as_ref()),
            _ => None,
        });
        let (Some(Expr::Array(stores)), None) = (declarations.next(), declarations.next()) else {
            return Err(unsupported(StaticNameError::StoreList));
        };
        let opened = stores
            .elems
            .iter()
            .map(literal)
            .collect::<Option<BTreeSet<_>>>()
            .ok_or_else(|| unsupported(StaticNameError::StoreList))?;
        let Self(names) = self;
        match stores.elems.len() {
            count
                if count == names.len()
                    && opened.len() == count
                    && names.values().all(|name| opened.contains(name)) =>
            {
                Ok(())
            }
            _ => Err(unsupported(StaticNameError::StoreMismatch)),
        }
    }
}

pub(super) struct GenerationState<'a> {
    pub(super) storage: &'a syn::File,
    pub(super) state: &'a syn::File,
}

impl GenerationState<'_> {
    pub(super) fn control_values(self) -> Result<BTreeMap<String, Vec<Value>>> {
        let Self { storage, state } = self;
        // An error writing Empty is not enough to infer that the row is absent.
        // The physical reader must also map an absent row to that state.
        let reader = Codec {
            file: storage,
            target: parse_quote!(SimpleGeneration),
            method: Method::Inherent("state"),
        };
        let reads = reader.matches_in()?;
        let [read] = reads.as_slice() else {
            return Err(CodecError::InvalidStateEncoding);
        };
        let Some(_) = read.arms.iter().find(|arm| {
            arm.guard.is_none()
                && arm.pat == parse_quote!(None)
                && *arm.body == parse_quote!(Ok(GenerationState::Empty))
        }) else {
            return Err(CodecError::InvalidStateEncoding);
        };
        let writer = Codec {
            file: state,
            target: parse_quote!(GenerationControlRow),
            method: Method::TryFrom(parse_quote!(&GenerationStateV2)),
        };
        let body = &writer.function()?.block;
        let rows = match body.stmts.as_slice() {
            [Stmt::Local(binding), Stmt::Expr(output, None)]
                if binding.pat == parse_quote!(text)
                    && *output == parse_quote!(Ok(Self(text.to_owned()))) =>
            {
                binding
                    .init
                    .as_ref()
                    .ok_or(CodecError::UnknownStateWriter)?
            }
            _ => return Err(CodecError::UnknownStateWriter),
        };
        let rows = match rows.expr.as_ref() {
            Expr::Match(rows) if *rows.expr == parse_quote!(state) => rows,
            _ => return Err(CodecError::UnknownStateWriter),
        };
        let markers = StaticCodec::Marker.read(state)?;
        let mut variants = BTreeMap::new();
        for arm in &rows.arms {
            let mut names = variant_names(&arm.pat)?;
            let name = names.pop().ok_or(CodecError::MissingStateVariant)?;
            let value = markers.value(arm)?;
            match variants.insert(name, vec![value]) {
                None => {}
                Some(_) => return Err(CodecError::InvalidStateEncoding),
            }
        }
        Ok(variants)
    }
}

impl StaticNames {
    fn value(&self, arm: &Arm) -> Result<Value> {
        let body = single_expression(&arm.body)?;
        match &arm.pat {
            pat if arm.guard.is_some() || matches!(pat, Pat::Or(_)) => {
                Err(CodecError::InvalidStateEncoding)
            }
            pat if *pat == parse_quote!(GenerationStateV2::Empty) => match body {
                Expr::Return(_)
                    if *body == parse_quote!(return Err(SimpleGeneration::failure())) =>
                {
                    Ok(json!({"type":"absent"}))
                }
                _ => Err(CodecError::InvalidStateEncoding),
            },
            pat if *pat == parse_quote!(GenerationStateV2::Retained(seal)) => self.retained(body),
            Pat::Path(path)
                if path
                    .path
                    .segments
                    .first()
                    .is_some_and(|s| s.ident == "GenerationStateV2") =>
            {
                self.marker(body)
            }
            _ => Err(CodecError::UnknownStateWriter),
        }
    }

    fn marker(&self, body: &Expr) -> Result<Value> {
        let Expr::Lit(_) = body else {
            return Err(CodecError::UnknownStateWriter);
        };
        let label = literal(body).ok_or(CodecError::UnknownStateWriter)?;
        let Self(names) = self;
        match names.values().find(|name| **name == label) {
            Some(name) => Ok(json!({"type":"string","literal":name})),
            None => Err(CodecError::MissingStateVariant),
        }
    }

    fn retained(&self, body: &Expr) -> Result<Value> {
        let Self(names) = self;
        let marker = names
            .get("Retained")
            .ok_or(CodecError::MissingStateVariant)?;
        let template = format!("{marker}:{{seal}}");
        let Expr::Return(ret) = body else {
            return Err(CodecError::UnknownStateWriter);
        };
        match ret.expr.as_deref() {
            Some(call) if *call == parse_quote!(Ok(Self(format!(#template)))) => {
                Ok(json!({"type":"string","prefix":format!("{marker}:"),"payload":"Sha256Hex"}))
            }
            Some(Expr::Call(call)) if *call.func == parse_quote!(Ok) && call.args.len() == 1 => {
                Err(CodecError::UnknownDigestFraming)
            }
            Some(_) | None => Err(CodecError::UnsupportedStateConstructor),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn unknown_naming_rule_keeps_its_parse_error() {
        let file = parse_quote! {
            enum marker { Unrelated }
            #[derive(strum::EnumString)]
            #[strum(serialize_all = "camelCase")]
            enum Marker { Retained }
        };
        assert!(matches!(
            StaticCodec::Marker.read(&file),
            Err(error @ CodecError::UnsupportedStaticNames { owner: StaticCodec::Marker, .. })
                if error.to_string() == "unsupported static string codec for Marker"
                    && error.source().and_then(Error::source).is_some_and(|cause| cause.is::<strum::ParseError>())
        ));
    }
}
