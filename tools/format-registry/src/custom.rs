//! Manual storage codecs do not have Serde tags to reflect. Inspect the
//! owning writer's exhaustive match to obtain the physical wire names. An
//! unrecognized writer expression requires an explicit new adapter.
mod generation;

use std::{collections::BTreeMap, fs, path::Path};

use crate::CheckpointField;
use generation::GenerationState;
pub use generation::StaticCodec;
use nook_app_common::ObjectVersion;
use quote::ToTokens;
use serde_json::{Value, json};
use syn::{Arm, Expr, ExprMatch, Item, Lit, Pat, Stmt, Type, parse_quote, visit::Visit};
use thiserror::Error;

type Result<T> = std::result::Result<T, CodecError>;

#[derive(Debug, Error)]
pub enum StaticNameError {
    #[error("missing enum declaration")]
    MissingEnum,
    #[error("expected EnumString with a single serialize_all rule")]
    InvalidRule,
    #[error("unsupported serialize_all casing")]
    Casing(#[from] strum::ParseError),
    #[error("expected unit variants without custom names")]
    InvalidVariant,
    #[error("expected a single array of literal store names")]
    StoreList,
    #[error("opened stores differ from declared names")]
    StoreMismatch,
}

#[derive(Debug, Error)]
pub enum CodecError {
    #[cfg(test)]
    #[error("missing fixture directory")]
    MissingFixtureDirectory,
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Rust(#[from] syn::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Event(#[from] nook_event_log::EventError),
    #[error("checkpoint field {key} failed round trip")]
    CheckpointRoundTrip { key: CheckpointField },
    #[error("storage key {key} does not identify revision {revision}")]
    StorageRevision {
        key: String,
        revision: ObjectVersion,
    },
    #[error("missing stored key {name}")]
    MissingStorageKey { name: String },
    #[error("missing exhaustive {enum_path} writer in {ty}::{function}")]
    MissingWriter {
        enum_path: String,
        ty: String,
        function: String,
    },
    #[error("missing codec {owner}::{method}")]
    MissingCodec { owner: String, method: String },
    #[error("missing physical database name")]
    MissingDatabaseName,
    #[error("unsupported static string codec for {owner}")]
    UnsupportedStaticNames {
        owner: StaticCodec,
        source: StaticNameError,
    },
    #[error("missing state variant")]
    MissingStateVariant,
    #[error("expected YAML section insertion")]
    YamlSectionInsertion,
    #[error("expected YAML section field")]
    YamlSectionField,
    #[error("missing YAML field name")]
    MissingYamlFieldName,
    #[error("unsupported YAML section codec")]
    UnsupportedYamlSection,
    #[error("unknown serialized YAML field")]
    UnknownYamlField,
    #[error("missing type")]
    MissingType,
    #[error("missing scalar reader")]
    MissingScalarReader,
    #[error("unexpected scalar reader")]
    InvalidScalarReader,
    #[error("missing scalar variant")]
    MissingScalarVariant,
    #[error("duplicate architecture scalar variant")]
    DuplicateScalarVariant,
    #[error("unsupported scalar read outcome")]
    UnsupportedScalarOutcome,
    #[error("expected one nonempty architecture scalar")]
    InvalidScalarSpelling,
    #[error("missing serialized struct")]
    MissingSerializedStruct,
    #[error("invalid Serde struct")]
    InvalidSerdeStruct,
    #[error("expected record fields")]
    MissingRecordFields,
    #[error("expected stable literal name")]
    ExpectedLiteralName,
    #[error("unexpected state encoding")]
    InvalidStateEncoding,
    #[error("unsupported state constructor")]
    UnsupportedStateConstructor,
    #[error("unknown retained digest framing")]
    UnknownDigestFraming,
    #[error("unrecognized generation state writer")]
    UnknownStateWriter,
    #[error("missing structured-clone conversion")]
    MissingCloneConversion,
    #[error("unknown structured-clone conversion")]
    UnknownCloneConversion,
    #[error("unknown structured-clone constructor")]
    UnknownCloneConstructor,
    #[error("unknown structured-clone scalar")]
    UnknownCloneScalar,
    #[error("missing array type")]
    MissingArrayType,
    #[error("missing item encoder")]
    MissingItemEncoder,
    #[error("unknown array item encoder")]
    UnknownArrayEncoder,
    #[error("unrecognized list element constructor")]
    UnknownElementConstructor,
    #[error("unrecognized list element type")]
    UnknownElementType,
    #[error("unsupported structured-clone array")]
    UnsupportedCloneArray,
    #[error("unsupported structured-clone type")]
    UnsupportedCloneType,
    #[error("empty variant pattern")]
    EmptyVariantPattern,
    #[error("ambiguous writer body")]
    AmbiguousWriterBody,
}

const STORAGE: &str = "nook-wasm/src/storage/generation.rs";
const STATE: &str = "nook-wasm/src/storage/generation/state.rs";
const GENERATION: &str = "nook-core/src/vault/vault_generation.rs";
const YAML: &str = "nook-core/src/vault/vault_format/vault_yaml.rs";
const ARCH: &str = "nook-core/src/vault/vault_architecture.rs";
const MODE: &str = "nook-core/src/vault/vault_architecture/device_mode.rs";

/// These original JSON payloads have no in-band tag. Their storage key or
/// per-store key prefix must agree with the concrete VERSION declaration.
pub(crate) struct RecordNamespace<'a>(pub(crate) &'a Path);

impl RecordNamespace<'_> {
    pub(crate) fn describe(&self, payload: (&str, ObjectVersion)) -> Result<Option<Value>> {
        let (path, revision) = payload;
        let read = |file: &str, name: &str| -> Result<String> {
            let directory = self
                .0
                .join("nook-app/nook-platform/nook-wasm/src/storage/keyring");
            let source = syn::parse_file(&fs::read_to_string(directory.join(file))?)?;
            string_constant(&source, name)
        };
        let (key, prefix) = match path {
            "nook_auth2::auth::keyring_directory::KeyringDirectoryV1" => (
                nook_auth2::KeyringDirectoryV1::STORAGE_KEY.to_owned(),
                false,
            ),
            "nook_wasm::storage::keyring::simple_genesis::PendingSimpleGenesisV1" => (
                read("simple_genesis.rs", "PENDING_SIMPLE_GENESIS_KEY")?,
                false,
            ),
            "nook_wasm::storage::keyring::reconciliation::progress::PendingKeyringReconciliationV2" => {
                (
                    read("reconciliation.rs", "PENDING_KEYRING_RECONCILIATION_PREFIX")?,
                    true,
                )
            }
            "nook_wasm::storage::keyring::recovery::cleanup::LocalKeyringRecoveryV1" => (
                read(
                    "recovery/cleanup.rs",
                    "PENDING_LOCAL_KEYRING_RECOVERY_CLEANUP_KEY",
                )?,
                false,
            ),
            _ => return Ok(None),
        };
        let delimiter = if prefix { ":" } else { "" };
        if !key.ends_with(&format!("_v{revision}{delimiter}")) {
            return Err(CodecError::StorageRevision { key, revision });
        }
        Ok(Some(if prefix {
            json!({"recordKeyPrefix":key})
        } else {
            json!({"recordKey":key})
        }))
    }
}

pub(crate) fn wire(root: &Path, rust_type: &str) -> Result<Option<Value>> {
    let platform = root.join("nook-app/nook-platform");
    let read = |path: &str| -> Result<syn::File> {
        Ok(syn::parse_file(&fs::read_to_string(platform.join(path))?)?)
    };
    match rust_type {
        "nook_core::vault::vault_generation::VaultGenerationStore" => {
            let stores = read(GENERATION)?;
            let entries = StaticCodec::VaultGenerationStoreV1.read(&stores)?;
            entries.verify_stores(&read(STORAGE)?)?;
            Ok(Some(json!({"indexedDbObjectStores": entries})))
        }
        "nook_core::vault::vault_generation::VaultGenerationFormat" => {
            let storage = read(STORAGE)?;
            let database = Codec {
                file: &storage,
                target: parse_quote!(GenerationConnection<'static>),
                method: Method::From(parse_quote!(GenerationDatabase)),
            };
            let names = literal_names(database.writer("GenerationDatabase")?)?;
            let mut formats = BTreeMap::new();
            let format = Codec {
                file: &storage,
                target: parse_quote!(GenerationDatabase),
                method: Method::From(parse_quote!(nook_core::VaultGenerationFormatV1)),
            };
            for arm in format.writer("VaultGenerationFormat")? {
                let name = path_tail(&arm.body)
                    .and_then(|key| names.get(&key))
                    .ok_or(CodecError::MissingDatabaseName)?;
                for variant in variant_names(&arm.pat)? {
                    formats.insert(variant, name);
                }
            }
            Ok(Some(json!({"indexedDbNamespaces":formats})))
        }
        "nook_wasm::storage::generation::GenerationStateV2" => {
            let storage = read(STORAGE)?;
            let state = read(STATE)?;
            let variants = GenerationState {
                storage: &storage,
                state: &state,
            }
            .control_values()?;
            Ok(Some(json!({"indexedDbControlValues":variants,
                "objectStore": string_constant(&storage, "CONTROL")?, "recordKey": string_constant(&storage, "STATE")?
            })))
        }
        "nook_core::vault::vault_generation::VaultGenerationValue" => {
            let storage = read(STORAGE)?;
            let mut variants = BTreeMap::new();
            let candidate = Codec {
                file: &storage,
                target: parse_quote!(SimpleGeneration),
                method: Method::Inherent("write_candidate"),
            };
            for arm in candidate.writer("VaultGenerationValue")? {
                let wire = clone_shape(&arm.body)?;
                for name in variant_names(&arm.pat)? {
                    variants.insert(name, wire);
                }
            }
            Ok(Some(json!({"structuredCloneTypes":variants})))
        }
        "nook_auth2::auth::multi_device::state::VaultMetaRecordV2" => {
            let yaml = read(YAML)?;
            let names = serialized_fields(&yaml, "StoredVaultYamlV2")?;
            let mut sections = BTreeMap::new();
            let records = Codec {
                file: &yaml,
                target: parse_quote!(StoredVaultYamlV2),
                method: Method::TryFrom(parse_quote!(&[StoredSecretRecord])),
            };
            for arm in records.writer("VaultMetaRecord")? {
                let Expr::MethodCall(push) = single_expression(&arm.body)? else {
                    return Err(CodecError::YamlSectionInsertion);
                };
                let Expr::Field(field) = &*push.receiver else {
                    return Err(CodecError::YamlSectionField);
                };
                let syn::Member::Named(field) = &field.member else {
                    return Err(CodecError::MissingYamlFieldName);
                };
                if push.method != "push" {
                    return Err(CodecError::UnsupportedYamlSection);
                }
                let section = names
                    .get(&field.to_string())
                    .ok_or(CodecError::UnknownYamlField)?;
                for variant in variant_names(&arm.pat)? {
                    sections.insert(variant, section);
                }
            }
            Ok(Some(json!({"yamlSections":sections})))
        }
        "nook_core::vault::vault_architecture::VaultTypeV2"
        | "nook_core::vault::vault_architecture::ReplicationTypeV2"
        | "nook_core::vault::vault_architecture::device_mode::DeviceModeV2" => {
            let name = rust_type
                .rsplit("::")
                .next()
                .ok_or(CodecError::MissingType)?;
            let source = read(if name == "DeviceModeV2" { MODE } else { ARCH })?;
            let mut spellings = BTreeMap::new();
            let codec = Codec {
                file: &source,
                target: syn::parse_str(name)?,
                method: Method::TryFrom(parse_quote!(&str)),
            };
            let readers = codec.matches_in()?;
            let [reader] = readers.as_slice() else {
                return Err(CodecError::MissingScalarReader);
            };
            for arm in &reader.arms {
                let Expr::Call(ok) = &*arm.body else {
                    return Err(CodecError::InvalidScalarReader);
                };
                match path_tail(&ok.func).as_deref() {
                    Some("Ok") => {
                        let variant = ok
                            .args
                            .first()
                            .and_then(path_tail)
                            .ok_or(CodecError::MissingScalarVariant)?;
                        let spelling = scalar_spelling(&arm.pat)?;
                        if spellings.insert(variant, [spelling]).is_some() {
                            return Err(CodecError::DuplicateScalarVariant);
                        }
                    }
                    Some("Err") => {}
                    _ => return Err(CodecError::UnsupportedScalarOutcome),
                }
            }
            Ok(Some(json!({"acceptedStrings":spellings})))
        }
        _ => crate::custom_events::wire(root, rust_type),
    }
}

fn string_constant(source: &syn::File, name: &str) -> Result<String> {
    source
        .items
        .iter()
        .find_map(|item| match item {
            Item::Const(item) if item.ident == name => literal(&item.expr),
            _ => None,
        })
        .ok_or_else(|| CodecError::MissingStorageKey { name: name.into() })
}

fn serialized_fields(file: &syn::File, ty: &str) -> Result<BTreeMap<String, String>> {
    use serde_derive_internals::{
        Ctxt, Derive,
        ast::{Container, Data},
    };
    use syn::parse_quote;
    let model = file
        .items
        .iter()
        .find_map(|item| match item {
            Item::Struct(s) if s.ident == ty => Some(s),
            _ => None,
        })
        .ok_or(CodecError::MissingSerializedStruct)?;
    let input = parse_quote!(#model);
    let cx = Ctxt::new();
    let container = Container::from_ast(&cx, &input, Derive::Serialize);
    cx.check()?;
    let Some(container) = container else {
        return Err(CodecError::InvalidSerdeStruct);
    };
    let Data::Struct(_, fields) = container.data else {
        return Err(CodecError::MissingRecordFields);
    };
    Ok(fields
        .into_iter()
        .filter_map(|field| {
            field.original.ident.as_ref().map(|id| {
                (
                    id.to_string(),
                    field.attrs.name().serialize_name().to_string(),
                )
            })
        })
        .collect())
}

fn literal_names(arms: &[Arm]) -> Result<BTreeMap<String, String>> {
    let mut names = BTreeMap::new();
    for arm in arms {
        let value = literal(&arm.body).ok_or(CodecError::ExpectedLiteralName)?;
        for variant in variant_names(&arm.pat)? {
            names.insert(variant, value.clone());
        }
    }
    Ok(names)
}

fn clone_shape(body: &Expr) -> Result<&'static str> {
    let Expr::MethodCall(into) = body else {
        return Err(CodecError::MissingCloneConversion);
    };
    if into.method != "into" {
        return Err(CodecError::UnknownCloneConversion);
    }
    match &*into.receiver {
        Expr::Call(call) => {
            let Expr::Path(path) = &*call.func else {
                return Err(CodecError::UnknownCloneConstructor);
            };
            let constructor = path
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>();
            if constructor == ["JsString", "from"] {
                Ok("string")
            } else if constructor == ["Uint8Array", "from"] {
                Ok("Uint8Array")
            } else {
                Err(CodecError::UnknownCloneScalar)
            }
        }
        Expr::MethodCall(collect) if collect.method == "collect" => {
            let generic = collect.turbofish.as_ref().and_then(|g| g.args.first());
            let Some(syn::GenericArgument::Type(Type::Path(ty))) = generic else {
                return Err(CodecError::MissingArrayType);
            };
            let Expr::MethodCall(map) = &*collect.receiver else {
                return Err(CodecError::MissingItemEncoder);
            };
            let Some(Expr::Closure(closure)) = map.args.first() else {
                return Err(CodecError::UnknownArrayEncoder);
            };
            let Expr::Call(item) = &*closure.body else {
                return Err(CodecError::UnknownElementConstructor);
            };
            let Expr::Path(path) = &*item.func else {
                return Err(CodecError::UnknownElementType);
            };
            let constructor: Vec<_> = path
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if ty.path.is_ident("Array")
                && map.method == "map"
                && constructor == ["JsString", "from"]
            {
                Ok("Array<string>")
            } else {
                Err(CodecError::UnsupportedCloneArray)
            }
        }
        _ => Err(CodecError::UnsupportedCloneType),
    }
}

#[derive(Default)]
struct Matches<'a>(Vec<&'a ExprMatch>);

impl<'a> Visit<'a> for Matches<'a> {
    fn visit_expr_match(&mut self, value: &'a ExprMatch) {
        self.0.push(value);
        syn::visit::visit_expr_match(self, value);
    }
}

/// Match the receiver and the complete trait path to exclude unrelated overloads.
struct Codec<'a> {
    file: &'a syn::File,
    target: Type,
    method: Method,
}

enum Method {
    Inherent(&'static str),
    From(Type),
    TryFrom(Type),
}

impl<'a> Codec<'a> {
    fn function(&self) -> Result<&'a syn::ImplItemFn> {
        let (contract, method): (Option<syn::Path>, _) = match &self.method {
            Method::Inherent(name) => (None, *name),
            Method::From(source) => (Some(parse_quote!(From<#source>)), "from"),
            Method::TryFrom(source) => (Some(parse_quote!(TryFrom<#source>)), "try_from"),
        };
        let mut bodies = self
            .file
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Impl(item)
                    if *item.self_ty == self.target
                        && item.trait_.as_ref().map(|(_, path, _)| path) == contract.as_ref() =>
                {
                    Some(&item.items)
                }
                _ => None,
            })
            .flatten()
            .filter_map(|member| match member {
                syn::ImplItem::Fn(function) if function.sig.ident == method => Some(function),
                _ => None,
            });
        match (bodies.next(), bodies.next()) {
            (Some(body), None) => Ok(body),
            (None, _) => Err(CodecError::MissingCodec {
                owner: self.target.to_token_stream().to_string(),
                method: method.into(),
            }),
            (Some(_), Some(_)) => Err(CodecError::AmbiguousWriterBody),
        }
    }

    fn matches_in(&self) -> Result<Vec<&'a ExprMatch>> {
        let mut matches = Matches::default();
        matches.visit_block(&self.function()?.block);
        let Matches(patterns) = matches;
        Ok(patterns)
    }

    fn writer(&self, enum_path: &str) -> Result<&'a [Arm]> {
        let mut writers = self.matches_in()?.into_iter().filter(|candidate| {
            !candidate.arms.is_empty()
                && candidate.arms.iter().all(|arm| {
                    let paths = pat_paths(&arm.pat);
                    !paths.is_empty()
                        && paths.iter().all(|path| {
                            path.segments
                                .first()
                                .is_some_and(|segment| segment.ident == enum_path)
                        })
                })
        });
        match (writers.next(), writers.next()) {
            (Some(found), None) => Ok(&found.arms),
            (None, _) => Err(CodecError::MissingWriter {
                enum_path: enum_path.into(),
                ty: self.target.to_token_stream().to_string(),
                function: self.function()?.sig.ident.to_string(),
            }),
            (Some(_), Some(_)) => Err(CodecError::AmbiguousWriterBody),
        }
    }
}

fn pat_paths(pat: &Pat) -> Vec<&syn::Path> {
    match pat {
        Pat::Or(or) => or.cases.iter().flat_map(pat_paths).collect(),
        Pat::Path(path) => vec![&path.path],
        Pat::TupleStruct(case) => vec![&case.path],
        _ => vec![],
    }
}

fn variant_names(pat: &Pat) -> Result<Vec<String>> {
    pat_paths(pat)
        .iter()
        .map(|p| {
            p.segments
                .last()
                .map(|s| s.ident.to_string())
                .ok_or(CodecError::EmptyVariantPattern)
        })
        .collect()
}

fn scalar_spelling(pat: &Pat) -> Result<String> {
    if let Pat::Lit(pattern) = pat
        && let Lit::Str(value) = &pattern.lit
    {
        let spelling = value.value();
        if !spelling.is_empty() {
            return Ok(spelling);
        }
    }
    Err(CodecError::InvalidScalarSpelling)
}

fn path_tail(value: &Expr) -> Option<String> {
    match value {
        Expr::Path(path) => path.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    }
}

fn literal(value: &Expr) -> Option<String> {
    match value {
        Expr::Lit(expr) => match &expr.lit {
            Lit::Str(lit) => Some(lit.value()),
            _ => None,
        },
        Expr::Block(block) => match block.block.stmts.last()? {
            Stmt::Expr(expr, None) => literal(expr),
            _ => None,
        },
        _ => None,
    }
}

fn single_expression(expr: &Expr) -> Result<&Expr> {
    match expr {
        Expr::Block(block) => match block.block.stmts.as_slice() {
            [Stmt::Expr(inner, _)] => Ok(inner),
            _ => Err(CodecError::AmbiguousWriterBody),
        },
        other => Ok(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn architecture_readers_have_one_explicit_spelling_per_variant() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for (path, expected) in [
            (
                "nook_core::vault::vault_architecture::VaultTypeV2",
                json!({"Simple":["simple"], "Sentinel":["sentinel"]}),
            ),
            (
                "nook_core::vault::vault_architecture::ReplicationTypeV2",
                json!({"Personal":["personal"], "Shared":["shared"]}),
            ),
            (
                "nook_core::vault::vault_architecture::device_mode::DeviceModeV2",
                json!({"Standard":["standard"], "AntiHacker":["anti-hacker"]}),
            ),
        ] {
            let contract = wire(&root, path)?.ok_or(CodecError::MissingScalarReader)?;
            assert_eq!(contract["acceptedStrings"], expected);
        }
        assert!(matches!(
            scalar_spelling(&syn::parse_quote!("")),
            Err(CodecError::InvalidScalarSpelling)
        ));
        assert!(scalar_spelling(&syn::parse_quote!("" | "standard")).is_err());
        Ok(())
    }

    #[test]
    fn physical_keys_identify_their_current_payload() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let namespace = RecordNamespace(&root);
        for (path, revision, envelope) in [
            (
                "nook_auth2::auth::keyring_directory::KeyringDirectoryV1",
                1,
                json!({"recordKey":"identity_directory_v1"}),
            ),
            (
                "nook_wasm::storage::keyring::simple_genesis::PendingSimpleGenesisV1",
                1,
                json!({"recordKey":"pending_simple_genesis_v1"}),
            ),
            (
                "nook_wasm::storage::keyring::recovery::cleanup::LocalKeyringRecoveryV1",
                1,
                json!({"recordKey":"pending_local_identity_recovery_cleanup_v1"}),
            ),
            (
                "nook_wasm::storage::keyring::reconciliation::progress::PendingKeyringReconciliationV2",
                2,
                json!({"recordKeyPrefix":"pending_identity_reconciliation_v2:"}),
            ),
        ] {
            assert_eq!(
                namespace.describe((path, ObjectVersion::new(revision)))?,
                Some(envelope)
            );
            assert!(
                namespace
                    .describe((path, ObjectVersion::new(3 - revision)))
                    .is_err()
            );
        }
        Ok(())
    }

    #[test]
    fn catalog_reads_custom_writers_from_the_requested_checkout() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let path = Path::new("nook-app/nook-platform").join(STORAGE);
        let source = fs::read_to_string(root.join(&path))?;
        let scratch = tempdir()?;
        let target = scratch.path().join(path);
        fs::create_dir_all(target.parent().ok_or(CodecError::MissingFixtureDirectory)?)?;
        let state_path = Path::new("nook-app/nook-platform").join(STATE);
        let control = fs::read_to_string(root.join(&state_path))?;
        let state_target = scratch.path().join(state_path);
        fs::create_dir_all(
            state_target
                .parent()
                .ok_or(CodecError::MissingFixtureDirectory)?,
        )?;
        let state = "nook_wasm::storage::generation::GenerationStateV2";
        let format = "nook_core::vault::vault_generation::VaultGenerationFormat";
        let value = "nook_core::vault::vault_generation::VaultGenerationValue";
        let writer = source.replace(
            "\"nook_simple_generation_2\"",
            "\"renamed_physical_database\"",
        );
        fs::write(&target, &writer)?;
        fs::write(
            &state_target,
            control
                .replace("    Staged,", "    Pending,")
                .replace("Marker::Staged", "Marker::Pending")
                .replace("\"staged\"", "\"pending\""),
        )?;
        let changed = wire(scratch.path(), state)?.ok_or(CodecError::UnknownStateWriter)?;
        assert_eq!(
            changed["indexedDbControlValues"]["Empty"],
            json!([{"type":"absent"}])
        );
        assert_eq!(
            changed["indexedDbControlValues"]["Retained"],
            json!([{"type":"string","prefix":"retained:","payload":"Sha256Hex"}])
        );
        assert_eq!(
            changed["indexedDbControlValues"]["Staged"][0]["literal"],
            "pending"
        );
        let changed = wire(scratch.path(), format)?.ok_or(CodecError::MissingDatabaseName)?;
        assert_eq!(
            changed["indexedDbNamespaces"]["Isolated"],
            "renamed_physical_database"
        );
        assert_eq!(changed["indexedDbNamespaces"]["Baseline"], "nook_db");
        fs::write(
            &state_target,
            control.replace("retained:{seal}", "{seal}:retained"),
        )?;
        assert!(matches!(
            wire(scratch.path(), state),
            Err(CodecError::UnknownDigestFraming)
        ));
        fs::write(&state_target, &control)?;
        fs::write(
            &target,
            writer.replace(
                "None => Ok(GenerationState::Empty)",
                "None => Ok(GenerationState::Staged)",
            ),
        )?;
        assert!(matches!(
            wire(scratch.path(), state),
            Err(CodecError::InvalidStateEncoding)
        ));
        fs::write(
            &target,
            writer.replace(
                "Uint8Array::from(bytes.as_slice())",
                "UnknownArray::from(bytes.as_slice())",
            ),
        )?;
        assert!(wire(scratch.path(), value).is_err());
        Ok(())
    }

    #[test]
    fn physical_object_stores_follow_only_supported_strum_rules() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let path = Path::new("nook-app/nook-platform").join(GENERATION);
        let source = fs::read_to_string(root.join(&path))?;
        let scratch = tempdir()?;
        let target = scratch.path().join(path);
        fs::create_dir_all(target.parent().ok_or(CodecError::MissingFixtureDirectory)?)?;
        let stores = "nook_core::vault::vault_generation::VaultGenerationStore";
        let current = wire(&root, stores)?.ok_or(CodecError::MissingDatabaseName)?;
        assert_eq!(
            current["indexedDbObjectStores"]["ProviderReceipts"],
            "provider_receipts"
        );
        let storage = Path::new("nook-app/nook-platform").join(STORAGE);
        let opened = fs::read_to_string(root.join(&storage))?;
        let connection = scratch.path().join(storage);
        fs::create_dir_all(
            connection
                .parent()
                .ok_or(CodecError::MissingFixtureDirectory)?,
        )?;
        fs::write(
            &connection,
            opened.replace("provider_receipts", "providerreceipts"),
        )?;
        fs::write(&target, source.replace("\"snake_case\"", "\"lowercase\""))?;
        let changed = wire(scratch.path(), stores)?.ok_or(CodecError::MissingDatabaseName)?;
        assert_eq!(
            changed["indexedDbObjectStores"]["ProviderReceipts"],
            "providerreceipts"
        );
        fs::write(&target, &source)?;
        assert!(matches!(
            wire(scratch.path(), stores),
            Err(error @ CodecError::UnsupportedStaticNames {
                owner: StaticCodec::VaultGenerationStoreV1,
                source: StaticNameError::StoreMismatch,
            }) if error.to_string() == "unsupported static string codec for VaultGenerationStoreV1"
        ));
        fs::write(&connection, opened)?;
        for invalid in [
            source.replace("\"snake_case\"", "\"camelCase\""),
            source.replace("strum::EnumString", "strum::IntoStaticStr"),
            source.replace(
                "    ProviderReceipts,",
                "    #[strum(serialize = \"different\")] ProviderReceipts,",
            ),
        ] {
            fs::write(&target, invalid)?;
            assert!(matches!(
                wire(scratch.path(), stores),
                Err(CodecError::UnsupportedStaticNames {
                    owner: StaticCodec::VaultGenerationStoreV1,
                    ..
                })
            ));
        }
        Ok(())
    }

    #[test]
    fn scalar_codec_requires_the_exact_borrowed_conversion() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let path = Path::new("nook-app/nook-platform").join(ARCH);
        let source = fs::read_to_string(root.join(&path))?;
        let scratch = tempdir()?;
        let target = scratch.path().join(path);
        fs::create_dir_all(target.parent().ok_or(CodecError::MissingFixtureDirectory)?)?;
        let vault = "nook_core::vault::vault_architecture::VaultTypeV2";
        fs::write(
            &target,
            source.replace(
                "\"simple\" => Ok(Self::Simple)",
                "\"changed\" => Ok(Self::Simple)",
            ),
        )?;
        let changed = wire(scratch.path(), vault)?.ok_or(CodecError::MissingScalarReader)?;
        assert_eq!(changed["acceptedStrings"]["Simple"], json!(["changed"]));
        fs::write(
            &target,
            source.replace(
                "TryFrom<&str> for VaultTypeV2",
                "TryFrom<&String> for VaultTypeV2",
            ),
        )?;
        assert!(matches!(
            wire(scratch.path(), vault),
            Err(CodecError::MissingCodec { .. })
        ));
        Ok(())
    }

    #[test]
    fn projection_section_names_follow_the_actual_serde_field() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let path = Path::new("nook-app/nook-platform").join(YAML);
        let source = fs::read_to_string(root.join(&path))?;
        let scratch = tempdir()?;
        let target = scratch.path().join(path);
        fs::create_dir_all(target.parent().ok_or(CodecError::MissingFixtureDirectory)?)?;
        fs::write(
            &target,
            source.replace(
                "sentinel_shares: Vec<ProjectionRecord>",
                "#[serde(rename = \"quorum_shares\")] sentinel_shares: Vec<ProjectionRecord>",
            ),
        )?;
        let value = wire(
            scratch.path(),
            "nook_auth2::auth::multi_device::state::VaultMetaRecordV2",
        )?
        .ok_or(CodecError::UnsupportedYamlSection)?;
        assert_eq!(value["yamlSections"]["SentinelShare"], "quorum_shares");
        Ok(())
    }
}
