//! Read the selected checkout's IndexedDB names and control-row codec.
use std::collections::BTreeMap;

use heck::ToSnakeCase;
use serde::Serialize;
use serde_json::{Value, json};
use syn::{Arm, Expr, Fields, Item, Pat, Stmt, Token, parse_quote, punctuated::Punctuated};

use super::{Codec, CodecError, Method, Result, literal, single_expression, variant_names};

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

#[derive(strum::IntoStaticStr)]
pub(super) enum StaticCodec {
    VaultGenerationStoreV1,
    Marker,
}

impl StaticCodec {
    pub(super) fn read(self, file: &syn::File) -> Result<StaticNames> {
        let owner = <&str>::from(self);
        let unsupported = || CodecError::UnsupportedStaticNames { owner };
        let model = file
            .items
            .iter()
            .find_map(|item| match item {
                Item::Enum(model) if model.ident == owner => Some(model),
                _ => None,
            })
            .ok_or_else(unsupported)?;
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
            (Some(rule), None) if paths.contains(&parse_quote!(strum::IntoStaticStr)) => {
                rule.parse_args::<syn::MetaNameValue>()?
            }
            _ => return Err(unsupported()),
        };
        let casing = match literal(&rule.value) {
            Some(value) if rule.path.is_ident("serialize_all") => {
                value.parse::<Casing>().map_err(|_| unsupported())?
            }
            _ => return Err(unsupported()),
        };
        let mut names = BTreeMap::new();
        for variant in &model.variants {
            match &variant.fields {
                Fields::Unit if variant.attrs.iter().all(|attr| attr.path().is_ident("doc")) => {}
                _ => return Err(unsupported()),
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
    fn marker(&self, expression: &Expr) -> Result<&str> {
        let Self(names) = self;
        let Expr::Path(path) = expression else {
            return Err(CodecError::UnknownStateWriter);
        };
        let mut parts = path.path.segments.iter();
        match (parts.next(), parts.next(), parts.next()) {
            (Some(owner), Some(variant), None) if owner.ident == "Marker" => names
                .get(&variant.ident.to_string())
                .map(String::as_str)
                .ok_or(CodecError::MissingStateVariant),
            _ => Err(CodecError::UnknownStateWriter),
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
            target: parse_quote!(String),
            method: Method::TryFrom(parse_quote!(&GenerationStateV2)),
        };
        let body = writer.body()?;
        let rows = match body.stmts.as_slice() {
            [Stmt::Local(binding), Stmt::Expr(output, None)]
                if binding.pat == parse_quote!(marker)
                    && *output == parse_quote!(Ok(<&str>::from(marker).to_owned())) =>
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
                Ok(json!({"type":"string","literal":self.marker(body)?}))
            }
            _ => Err(CodecError::UnknownStateWriter),
        }
    }

    fn retained(&self, body: &Expr) -> Result<Value> {
        let Expr::Return(ret) = body else {
            return Err(CodecError::UnknownStateWriter);
        };
        let call = match ret.expr.as_deref() {
            Some(Expr::Call(call)) if *call.func == parse_quote!(Ok) && call.args.len() == 1 => {
                call
            }
            _ => return Err(CodecError::UnsupportedStateConstructor),
        };
        let Some(Expr::Macro(mac)) = call.args.first() else {
            return Err(CodecError::UnknownDigestFraming);
        };
        let args = mac
            .mac
            .parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)?;
        let mut args = args.iter();
        let marker = match (args.next(), args.next(), args.next()) {
            (Some(template), Some(Expr::Call(marker)), None)
                if mac.mac.path.is_ident("format")
                    && *template == parse_quote!("{}:{seal}")
                    && *marker.func == parse_quote!(<&str>::from)
                    && marker.args.len() == 1 =>
            {
                marker
            }
            _ => return Err(CodecError::UnknownDigestFraming),
        };
        let name = self.marker(marker.args.first().ok_or(CodecError::MissingStateVariant)?)?;
        Ok(json!({"type":"string","prefix":format!("{name}:"),"payload":"Sha256Hex"}))
    }
}
