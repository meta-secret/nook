//! Manual storage codecs do not have Serde tags to reflect. Inspect the
//! owning writer's exhaustive match to obtain the physical wire names. An
//! unrecognized writer expression requires an explicit new adapter.
use std::{collections::BTreeMap, error::Error, fs, path::Path};

use nook_app_common::{ObjectVersion, Versioned};
use nook_event_log::IdentityEventV2;
use quote::ToTokens;
use serde_json::{Value, json};
use syn::{Arm, Expr, ExprMatch, Item, Lit, Pat, Stmt, Type, visit::Visit};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const STORAGE: &str = "nook-wasm/src/storage/generation.rs";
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
                .join("nook-app/nook-platform/nook-wasm/src/storage/identity_record");
            let source = syn::parse_file(&fs::read_to_string(directory.join(file))?)?;
            string_constant(&source, name)
        };
        let (key, prefix) = match path {
            "nook_auth2::auth::identity_directory::IdentityDirectoryV1" => (
                nook_auth2::IdentityDirectoryV1::STORAGE_KEY.to_owned(),
                false,
            ),
            "nook_wasm::storage::identity_record::simple_genesis::PendingSimpleGenesisV1" => (
                read("simple_genesis.rs", "PENDING_SIMPLE_GENESIS_KEY")?,
                false,
            ),
            "nook_wasm::storage::identity_record::reconciliation::progress::PendingIdentityReconciliationV2" => {
                (
                    read(
                        "reconciliation.rs",
                        "PENDING_IDENTITY_RECONCILIATION_PREFIX",
                    )?,
                    true,
                )
            }
            "nook_wasm::storage::identity_record::recovery::cleanup::LocalIdentityRecoveryV1" => (
                read(
                    "recovery/cleanup.rs",
                    "PENDING_LOCAL_IDENTITY_RECOVERY_CLEANUP_KEY",
                )?,
                false,
            ),
            _ => return Ok(None),
        };
        let delimiter = if prefix { ":" } else { "" };
        if !key.ends_with(&format!("_v{revision}{delimiter}")) {
            return Err(format!("storage key {key} does not identify revision {revision}").into());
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
        "nook_event_log::identity_control::wire::storage::IdentityEnvelopeVersion" => {
            let source = read("nook-event-log/src/identity_control/wire/storage.rs")?;
            Ok(Some(EnvelopeWriter::describe(&source)?))
        }
        "nook_core::vault::vault_generation::VaultGenerationStore" => {
            let stores = read(GENERATION)?;
            let entries = writer(&stores, "VaultGenerationStoreV1", "as_str", "Self")?;
            Ok(Some(
                json!({"indexedDbObjectStores": literal_names(entries)?}),
            ))
        }
        "nook_core::vault::vault_generation::VaultGenerationFormat" => {
            let storage = read(STORAGE)?;
            let names = literal_names(writer(&storage, "GenerationDatabase", "name", "Self")?)?;
            let mut formats = BTreeMap::new();
            for arm in writer(
                &storage,
                "GenerationDatabase",
                "for_format",
                "VaultGenerationFormat",
            )? {
                let name = path_tail(&arm.body)
                    .and_then(|key| names.get(&key))
                    .ok_or("missing physical database name")?;
                for variant in variant_names(&arm.pat)? {
                    formats.insert(variant, name);
                }
            }
            Ok(Some(json!({"indexedDbNamespaces":formats})))
        }
        "nook_wasm::storage::generation::GenerationState" => {
            let storage = read(STORAGE)?;
            let mut variants = BTreeMap::<String, Vec<Value>>::new();
            for arm in writer(&storage, "GenerationStateV1", "stored", "Self")? {
                let name = variant_names(&arm.pat)?
                    .pop()
                    .ok_or("missing state variant")?;
                variants
                    .entry(name)
                    .or_default()
                    .push(state_value(&arm.body)?);
            }
            Ok(Some(json!({"indexedDbControlValues":variants,
                "objectStore": string_constant(&storage, "CONTROL")?, "recordKey": string_constant(&storage, "STATE")?
            })))
        }
        "nook_core::vault::vault_generation::VaultGenerationValue" => {
            let storage = read(STORAGE)?;
            let mut variants = BTreeMap::new();
            for arm in writer(
                &storage,
                "SimpleGeneration",
                "write_candidate",
                "VaultGenerationValue",
            )? {
                let wire = clone_shape(&arm.body)?;
                for name in variant_names(&arm.pat)? {
                    variants.insert(name, wire);
                }
            }
            Ok(Some(json!({"structuredCloneTypes":variants})))
        }
        "nook_auth2::auth::multi_device::state::VaultMetaRecord" => {
            let yaml = read(YAML)?;
            let names = serialized_fields(&yaml, "StoredVaultYamlV1")?;
            let mut sections = BTreeMap::new();
            for arm in writer(
                &yaml,
                "StoredVaultYamlV1",
                "from_records",
                "VaultMetaRecord",
            )? {
                let Expr::MethodCall(push) = single_expression(&arm.body)? else {
                    return Err("expected YAML section insertion".into());
                };
                let Expr::Field(field) = &*push.receiver else {
                    return Err("expected YAML section field".into());
                };
                let syn::Member::Named(field) = &field.member else {
                    return Err("missing YAML field name".into());
                };
                if push.method != "push" {
                    return Err("unsupported YAML section codec".into());
                }
                let section = names
                    .get(&field.to_string())
                    .ok_or("unknown serialized YAML field")?;
                for variant in variant_names(&arm.pat)? {
                    sections.insert(variant, section);
                }
            }
            Ok(Some(json!({"yamlSections":sections})))
        }
        "nook_core::vault::vault_architecture::VaultType"
        | "nook_core::vault::vault_architecture::ReplicationType"
        | "nook_core::vault::vault_architecture::device_mode::DeviceMode" => {
            let name = rust_type.rsplit("::").next().ok_or("missing type")?;
            let source = read(if name == "DeviceMode" { MODE } else { ARCH })?;
            let mut aliases = BTreeMap::new();
            for arm in matches_in(&source, &format!("{name}V1"), "parse")?
                .first()
                .ok_or("missing scalar reader")?
                .arms
                .iter()
            {
                let Expr::Call(ok) = &*arm.body else {
                    return Err("unexpected scalar reader".into());
                };
                match path_tail(&ok.func).as_deref() {
                    Some("Ok") => {
                        let variant = ok
                            .args
                            .first()
                            .and_then(path_tail)
                            .ok_or("missing scalar variant")?;
                        aliases.insert(variant, string_patterns(&arm.pat)?);
                    }
                    Some("Err") => {}
                    _ => return Err("unsupported scalar read outcome".into()),
                }
            }
            Ok(Some(json!({"acceptedStrings":aliases})))
        }
        _ => crate::custom_events::wire(root, rust_type),
    }
}

/// Rustdoc links the Serde conversion to u32. The provider of
/// that scalar must be the payload's derived revision, never a second literal.
struct EnvelopeWriter;

impl EnvelopeWriter {
    fn describe(source: &syn::File) -> Result<Value> {
        for item in &source.items {
            let Item::Impl(conversion) = item else {
                continue;
            };
            let Some((_, trait_path, _)) = &conversion.trait_ else {
                continue;
            };
            if trait_path.to_token_stream().to_string() != "From < IdentityEnvelopeVersion >"
                || conversion.self_ty.to_token_stream().to_string() != "u32"
            {
                continue;
            }
            let [syn::ImplItem::Fn(method)] = conversion.items.as_slice() else {
                return Err("expected the envelope revision conversion".into());
            };
            match method.block.stmts.as_slice() {
                [Stmt::Expr(Expr::MethodCall(call), None)]
                    if call.method == "get"
                        && call.args.is_empty()
                        && call.turbofish.is_none()
                        && call.receiver.to_token_stream().to_string()
                            == "IdentityEventV2 :: VERSION" =>
                {
                    return Ok(json!({"version": IdentityEventV2::VERSION}));
                }
                _ => return Err("expected the derived identity envelope revision".into()),
            }
        }
        Err("missing identity envelope writer".into())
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
        .ok_or_else(|| format!("missing stored key {name}").into())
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
        .ok_or("missing serialized struct")?;
    let input = parse_quote!(#model);
    let cx = Ctxt::new();
    let container = Container::from_ast(&cx, &input, Derive::Serialize);
    cx.check()?;
    let Some(container) = container else {
        return Err("invalid Serde struct".into());
    };
    let Data::Struct(_, fields) = container.data else {
        return Err("expected record fields".into());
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
        let value = literal(&arm.body).ok_or("expected stable literal name")?;
        for variant in variant_names(&arm.pat)? {
            names.insert(variant, value.clone());
        }
    }
    Ok(names)
}

fn state_value(body: &Expr) -> Result<Value> {
    if path_tail(body).as_deref() == Some("None") {
        return Ok(json!({"type":"absent"}));
    }
    let Expr::Call(call) = body else {
        return Err("unexpected state encoding".into());
    };
    if path_tail(&call.func).as_deref() != Some("Some") {
        return Err("unsupported state constructor".into());
    }
    match call.args.first() {
        Some(Expr::MethodCall(method)) if method.method == "to_owned" => Ok(
            json!({"type":"string","literal":literal(&method.receiver).ok_or("expected string literal")?}),
        ),
        Some(Expr::Macro(mac)) if mac.mac.path.is_ident("format") => {
            let template: syn::LitStr = syn::parse2(mac.mac.tokens.clone())?;
            let prefix = template
                .value()
                .strip_suffix("{seal}")
                .ok_or("unknown retained digest framing")?
                .to_owned();
            Ok(json!({"type":"string","prefix":prefix,"payload":"Sha256Hex"}))
        }
        _ => Err("unrecognized generation state writer".into()),
    }
}

fn clone_shape(body: &Expr) -> Result<&'static str> {
    let Expr::MethodCall(into) = body else {
        return Err("missing structured-clone conversion".into());
    };
    if into.method != "into" {
        return Err("unknown structured-clone conversion".into());
    }
    match &*into.receiver {
        Expr::Call(call) => {
            let Expr::Path(path) = &*call.func else {
                return Err("unknown structured-clone constructor".into());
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
                Err("unknown structured-clone scalar".into())
            }
        }
        Expr::MethodCall(collect) if collect.method == "collect" => {
            let generic = collect.turbofish.as_ref().and_then(|g| g.args.first());
            let Some(syn::GenericArgument::Type(Type::Path(ty))) = generic else {
                return Err("missing array type".into());
            };
            let Expr::MethodCall(map) = &*collect.receiver else {
                return Err("missing item encoder".into());
            };
            let Some(Expr::Closure(closure)) = map.args.first() else {
                return Err("unknown array item encoder".into());
            };
            let Expr::Call(item) = &*closure.body else {
                return Err("unrecognized list element constructor".into());
            };
            let Expr::Path(path) = &*item.func else {
                return Err("unrecognized list element type".into());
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
                Err("unsupported structured-clone array".into())
            }
        }
        _ => Err("unsupported structured-clone type".into()),
    }
}

fn writer<'a>(file: &'a syn::File, ty: &str, function: &str, enum_path: &str) -> Result<&'a [Arm]> {
    matches_in(file, ty, function)?
        .into_iter()
        .find(|m| {
            m.arms.iter().all(|a| {
                pat_paths(&a.pat).iter().all(|p| {
                    p.segments
                        .first()
                        .is_some_and(|segment| segment.ident == enum_path)
                }) && !pat_paths(&a.pat).is_empty()
            })
        })
        .map(|m| m.arms.as_slice())
        .ok_or_else(|| format!("missing exhaustive {enum_path} writer in {ty}::{function}").into())
}

#[derive(Default)]
struct Matches<'a>(Vec<&'a ExprMatch>);

impl<'a> Visit<'a> for Matches<'a> {
    fn visit_expr_match(&mut self, value: &'a ExprMatch) {
        self.0.push(value);
        syn::visit::visit_expr_match(self, value);
    }
}

fn matches_in<'a>(file: &'a syn::File, owner: &str, method: &str) -> Result<Vec<&'a ExprMatch>> {
    let mut found = Matches::default();
    for item in &file.items {
        let Item::Impl(item) = item else {
            continue;
        };
        let Type::Path(ty) = &*item.self_ty else {
            continue;
        };
        if !ty.path.is_ident(owner) {
            continue;
        }
        for member in &item.items {
            if let syn::ImplItem::Fn(f) = member
                && f.sig.ident == method
            {
                found.visit_block(&f.block);
            }
        }
    }
    if found.0.is_empty() {
        Err(format!("missing codec {owner}::{method}").into())
    } else {
        Ok(found.0)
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
                .ok_or_else(|| "empty variant pattern".into())
        })
        .collect()
}

fn string_patterns(pat: &Pat) -> Result<Vec<String>> {
    match pat {
        Pat::Or(or) => or
            .cases
            .iter()
            .map(string_patterns)
            .collect::<Result<Vec<_>>>()
            .map(|v| v.into_iter().flatten().collect()),
        Pat::Lit(literal) => match &literal.lit {
            Lit::Str(lit) => Ok(vec![lit.value()]),
            _ => Err("non-string parser".into()),
        },
        _ => Err("unrecognized parser pattern".into()),
    }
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
            _ => Err("ambiguous writer body".into()),
        },
        other => Ok(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn physical_keys_identify_their_payload_and_ignore_the_cleanup_only_prefix() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let namespace = RecordNamespace(&root);
        for (path, revision, envelope) in [
            (
                "nook_auth2::auth::identity_directory::IdentityDirectoryV1",
                1,
                json!({"recordKey":"identity_directory_v1"}),
            ),
            (
                "nook_wasm::storage::identity_record::simple_genesis::PendingSimpleGenesisV1",
                1,
                json!({"recordKey":"pending_simple_genesis_v1"}),
            ),
            (
                "nook_wasm::storage::identity_record::recovery::cleanup::LocalIdentityRecoveryV1",
                1,
                json!({"recordKey":"pending_local_identity_recovery_cleanup_v1"}),
            ),
            (
                "nook_wasm::storage::identity_record::reconciliation::progress::PendingIdentityReconciliationV2",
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
    fn the_envelope_writer_cannot_duplicate_its_revision_as_a_literal() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let source = fs::read_to_string(
            root.join("nook-app/nook-platform/nook-event-log/src/identity_control/wire/storage.rs"),
        )?;
        let derived = EnvelopeWriter::describe(&syn::parse_file(&source)?)?;
        assert_eq!(derived["version"], json!(IdentityEventV2::VERSION));
        let duplicate = source.replace("IdentityEventV2::VERSION.get()", "2");
        assert!(EnvelopeWriter::describe(&syn::parse_file(&duplicate)?).is_err());
        Ok(())
    }

    #[test]
    fn catalog_reads_custom_writers_from_the_requested_checkout() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let path = Path::new("nook-app/nook-platform").join(STORAGE);
        let source = fs::read_to_string(root.join(&path))?;
        let scratch = tempdir()?;
        let target = scratch.path().join(path);
        fs::create_dir_all(target.parent().ok_or("missing storage directory")?)?;
        let state = "nook_wasm::storage::generation::GenerationState";
        let format = "nook_core::vault::vault_generation::VaultGenerationFormat";
        let value = "nook_core::vault::vault_generation::VaultGenerationValue";
        let writer = source
            .replace(
                "Some(\"staged\".to_owned())",
                "Some(\"pending\".to_owned())",
            )
            .replace(
                "\"nook_simple_generation_2\"",
                "\"renamed_physical_database\"",
            );
        fs::write(&target, &writer)?;
        let changed = wire(scratch.path(), state)?.ok_or("missing state codec")?;
        assert_eq!(
            changed["indexedDbControlValues"]["Staged"][0]["literal"],
            "pending"
        );
        let changed = wire(scratch.path(), format)?.ok_or("missing layout")?;
        assert_eq!(
            changed["indexedDbNamespaces"]["Isolated"],
            "renamed_physical_database"
        );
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
    fn projection_section_names_follow_the_actual_serde_field() -> Result<()> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let path = Path::new("nook-app/nook-platform").join(YAML);
        let source = fs::read_to_string(root.join(&path))?;
        let scratch = tempdir()?;
        let target = scratch.path().join(path);
        fs::create_dir_all(target.parent().ok_or("missing model directory")?)?;
        fs::write(&target,source.replace("pub(super) sentinel_shares: Vec<StoredSecretRecord>", "#[serde(rename = \"quorum_shares\")] pub(super) sentinel_shares: Vec<StoredSecretRecord>"))?;
        let value = wire(
            scratch.path(),
            "nook_auth2::auth::multi_device::state::VaultMetaRecord",
        )?
        .ok_or("missing YAML sections")?;
        assert_eq!(value["yamlSections"]["SentinelShare"], "quorum_shares");
        Ok(())
    }
}
