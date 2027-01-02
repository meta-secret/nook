//! Preserve the released descriptor spelling after checking the actual compiler
//! types and their wire conversions. No descriptor is read from the archive here.
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use nook_auth2::WrappedDeviceIdentityV2;
use nook_event_log::Ed25519Signature;
use serde_json::{Value, json};

use super::document::{Graph, Shape, ShapeKind, array};
use super::{DiscoveryError, KeyringRename, ROOTS, Result, Traversal, serde_model};
use crate::{DiscoveredType, HistoricalPayload, TypeKind};

const PROTECTED: &str = "nook_auth2::auth::device_key_protection::protected_identity";
const SIGNING_KEY: &str = "nook_auth2::wire::metadata::DeviceSigningPublicKeyV1";
const STRING: &str = "alloc::string::String";
const SEARCH_ENTRY: &str = "nook_core::vault::vault_search_catalog::SecretSearchCatalogEntry";
const SIGNING_CODEC: &str = r#"#[serde(try_from = "String", into = "String")]"#;
const PARAMETER_CODEC: &str = r#"#[serde(try_from = "String", into = "&'static str")]"#;

/// Scalar fields allowed in the released device protection records.
#[derive(Clone, Copy, Debug, Eq, PartialEq, strum::EnumString)]
pub enum ProtectionParameter {
    #[strum(serialize = "kdf")]
    PasskeyKdf,
    #[strum(serialize = "cipher")]
    DeviceCipher,
    #[strum(serialize = "device_mode")]
    WrappedDeviceMode,
}

impl std::fmt::Display for ProtectionParameter {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(DerivedCodec::from(*self).path)
    }
}

struct DerivedCodec<'a> {
    path: &'a str,
    attribute: &'a str,
    links: &'a [&'a str],
}

impl From<ProtectionParameter> for DerivedCodec<'static> {
    fn from(parameter: ProtectionParameter) -> Self {
        use ProtectionParameter::{DeviceCipher, PasskeyKdf, WrappedDeviceMode};
        Self {
            path: match parameter {
                PasskeyKdf => {
                    "nook_auth2::auth::device_key_protection::protected_identity::PasskeyKdf"
                }
                DeviceCipher => {
                    "nook_auth2::auth::device_key_protection::protected_identity::DeviceCipher"
                }
                WrappedDeviceMode => {
                    "nook_auth2::auth::device_key_protection::protected_identity::WrappedDeviceMode"
                }
            },
            attribute: PARAMETER_CODEC,
            links: &[STRING],
        }
    }
}

impl DerivedCodec<'static> {
    fn project_parameter(
        parameter: ProtectionParameter,
        fields: &mut [Value],
        links: &mut BTreeSet<String>,
    ) -> Result<()> {
        let codec = Self::from(parameter);
        let field = fields
            .iter_mut()
            .find(|field| {
                // Most fields in a record are not protection parameters.
                field["name"]
                    .as_str()
                    .map(str::parse::<ProtectionParameter>)
                    == Some(Ok(parameter))
            })
            .ok_or(DiscoveryError::MissingProtectionField { parameter })?;
        if field["ty"] != json!({"path":codec.path,"args":null})
            || !array(&field["attrs"])?.is_empty()
            || !links.remove(codec.path)
        {
            return Err(DiscoveryError::ProtectionFieldType { parameter });
        }
        field["ty"] = json!({"path":STRING,"args":null});
        Ok(())
    }
}

impl Graph {
    const PASSKEY_PROFILE: &str = "nook_core::vault::device_access::PasskeyAccessProfile";
    const CREDENTIAL_LABEL: &str =
        "nook_auth2::auth::device_key_protection::webauthn_bytes::CredentialLabel";
    const GENESIS_EVENT: &str =
        "nook_wasm::storage::keyring::simple_genesis::PendingSimpleGenesisEvent";
    const EVENT_DOCUMENT: &str = "nook_event_log::event_bytes::EventStorageDocument";
    const EVENT_SIGNATURE: &str = "nook_event_log::canonical::Ed25519Signature";

    fn check_transparent_string(&self, path: &str) -> Result<()> {
        let wrapper = self.derived(DerivedCodec {
            path,
            attribute: "#[serde(transparent)]",
            links: &[],
        })?;
        let scalar = json!({"style":"tuple","fields":[
            {"name":"0","attrs":[],"ty":{"path":STRING,"args":null}}
        ]});
        match wrapper.kind {
            ShapeKind::Struct
                if wrapper.definition["body"] == scalar
                    && wrapper.links == BTreeSet::from([STRING.to_owned()])
                    && !self.versions.contains_key(path) =>
            {
                Ok(())
            }
            ShapeKind::Struct | ShapeKind::Enum | ShapeKind::TypeAlias => {
                Err(DiscoveryError::ReleasedCodec {
                    path: path.to_owned(),
                })
            }
        }
    }

    // The original profile stores the fingerprint as a String. Verify both
    // derived codecs before projecting just that field onto its wire type.
    fn released_credential_label(&mut self) -> Result<()> {
        self.check_transparent_string(Self::CREDENTIAL_LABEL)?;
        self.derived(DerivedCodec {
            path: Self::PASSKEY_PROFILE,
            attribute: r#"#[serde(rename_all = "camelCase", deny_unknown_fields)]"#,
            links: &[],
        })?;
        let invalid = || DiscoveryError::ReleasedCodec {
            path: format!("{}::credential_fingerprint", Self::PASSKEY_PROFILE),
        };
        let Some(Ok(profile)) = self.shapes.get_mut(Self::PASSKEY_PROFILE) else {
            return Err(invalid());
        };
        let field = match profile.kind {
            ShapeKind::Struct if profile.definition["body"]["style"] == "struct" => {
                profile.definition.pointer_mut("/body/fields/0")
            }
            ShapeKind::Struct | ShapeKind::Enum | ShapeKind::TypeAlias => None,
        };
        let fingerprint = json!({
            "name":"credential_fingerprint","attrs":[],
            "ty":{"path":Self::CREDENTIAL_LABEL,"args":null}
        });
        match field {
            Some(field)
                if *field == fingerprint && profile.links.contains(Self::CREDENTIAL_LABEL) =>
            {
                profile.links.remove(Self::CREDENTIAL_LABEL);
                field["ty"]["path"] = STRING.into();
                profile.links.insert(STRING.to_owned());
                Ok(())
            }
            Some(_) | None => Err(invalid()),
        }
    }

    fn released_genesis_event(&mut self) -> Result<()> {
        self.check_transparent_string(Self::EVENT_DOCUMENT)?;
        self.derived(DerivedCodec {
            path: Self::GENESIS_EVENT,
            attribute: r#"#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]"#,
            links: &[],
        })?;
        let invalid = || DiscoveryError::ReleasedCodec {
            path: format!("{}::EventPinned::event_yaml", Self::GENESIS_EVENT),
        };
        let Some(Ok(event)) = self.shapes.get_mut(Self::GENESIS_EVENT) else {
            return Err(invalid());
        };
        let pinned = &event.definition["variants"][1];
        let field = match event.kind {
            ShapeKind::Enum
                if pinned["name"] == "EventPinned"
                    && pinned["attrs"] == json!([])
                    && pinned["discriminant"].is_null()
                    && pinned["body"]["style"] == "struct" =>
            {
                event.definition.pointer_mut("/variants/1/body/fields/0")
            }
            ShapeKind::Struct | ShapeKind::Enum | ShapeKind::TypeAlias => None,
        };
        let document = json!({
            "name":"event_yaml","attrs":[r#"#[serde(rename = "eventYaml")]"#],
            "ty":{"path":Self::EVENT_DOCUMENT,"args":null}
        });
        match field {
            Some(field) if *field == document && event.links.contains(Self::EVENT_DOCUMENT) => {
                event.links.remove(Self::EVENT_DOCUMENT);
                field["ty"]["path"] = STRING.into();
                event.links.insert(STRING.to_owned());
                Ok(())
            }
            Some(_) | None => Err(invalid()),
        }
    }

    // Signature bytes are decoded admission evidence. Keep the compiler's
    // encoded field only after the production writer preserves its spelling.
    fn released_signature(&mut self) -> Result<()> {
        let path = Self::EVENT_SIGNATURE;
        let invalid = || DiscoveryError::ReleasedCodec { path: path.into() };
        let signature = self
            .shapes
            .get_mut(path)
            .ok_or_else(invalid)?
            .as_mut()
            .map_err(|source| DiscoveryError::ReleasedShape {
                path: path.into(),
                source: source.clone(),
            })?;
        let attrs = &signature.definition["attrs"];
        let links = BTreeSet::from([STRING.to_owned()]);
        let body = json!({"style":"struct","fields":[
            {"name":"encoded","attrs":[],"ty":{"path":STRING,"args":null}},
            {"name":"bytes","attrs":[],"ty":{"array":{"type":{"primitive":"u8"},"len":"64"}}}
        ]});
        match signature.kind {
            ShapeKind::Struct
                if signature.definition["body"] == body
                    && attrs == &json!([r#"#[serde(try_from = "String")]"#])
                    && signature.links == links
                    && self.conversions.links(path, attrs)? == links
                    && self.serializers.contains(path)
                    && self.deserializers.contains(path)
                    && self.derived_deserializers.contains(path)
                    && self.handwritten.contains(path)
                    && !self.versions.contains_key(path) => {}
            ShapeKind::Struct | ShapeKind::Enum | ShapeKind::TypeAlias => return Err(invalid()),
        }
        let spelling = json!(format!("ed25519:{}", "aF".repeat(64)));
        let parsed: Ed25519Signature = serde_json::from_value(spelling.clone())?;
        let non_hex = json!(format!("ed25519:{}", "g0".repeat(64)));
        match serde_json::from_value::<Ed25519Signature>(non_hex) {
            Err(_) if serde_json::to_value(&parsed)? == spelling => {}
            Ok(_) | Err(_) => return Err(invalid()),
        }
        let fields = signature.definition["body"]["fields"]
            .as_array_mut()
            .ok_or_else(invalid)?;
        fields.truncate(1);
        fields[0]["name"] = "0".into();
        signature.definition["body"]["style"] = "tuple".into();
        Ok(())
    }

    // The first bucket descriptor recorded the Rust type even for the
    // in-memory search cache. Only this skipped slot can retain that spelling.
    fn released_search_cache(&mut self) -> Result<()> {
        let invalid = || DiscoveryError::ReleasedCodec {
            path: format!("{SEARCH_ENTRY}::normalized_search_text"),
        };
        let entry = self
            .shapes
            .get_mut(SEARCH_ENTRY)
            .ok_or_else(invalid)?
            .as_mut()
            .map_err(|source| DiscoveryError::ReleasedShape {
                path: format!("{SEARCH_ENTRY}::normalized_search_text"),
                source: source.clone(),
            })?;
        if entry.kind != ShapeKind::Struct
            || !self.serializers.contains(SEARCH_ENTRY)
            || !self.deserializers.contains(SEARCH_ENTRY)
            || self.handwritten.contains(SEARCH_ENTRY)
        {
            return Err(invalid());
        }
        let cache = entry
            .definition
            .pointer_mut("/body/fields")
            .and_then(Value::as_array_mut)
            .and_then(|fields| {
                fields
                    .iter_mut()
                    .find(|field| field["name"] == "normalized_search_text")
            })
            .ok_or_else(invalid)?;
        if cache["attrs"] != json!(["#[serde(skip)]"])
            || cache["ty"] != json!({"path":"secrecy::SecretString","args":null})
        {
            return Err(invalid());
        }
        cache["ty"]["path"] = STRING.into();
        Ok(())
    }

    // Check both directions of the compiler-resolved Serde conversion.
    fn derived(&self, codec: DerivedCodec<'_>) -> Result<&Shape> {
        let DerivedCodec {
            path,
            attribute: attr,
            links,
        } = codec;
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

    fn check_parameter(&self, parameter: ProtectionParameter) -> Result<()> {
        let atom = self.derived(parameter.into())?;
        let [variant] = array(&atom.definition["variants"])?.as_slice() else {
            return Err(DiscoveryError::ParameterCount);
        };
        if atom.kind != ShapeKind::Enum
            || variant["body"]["style"] != "unit"
            || !array(&variant["attrs"])?.is_empty()
        {
            return Err(DiscoveryError::ParameterShape);
        }

        Ok(())
    }
}

pub(super) struct ReleasedGraph {
    graph: Graph,
}

impl ReleasedGraph {
    pub(super) fn current_inventory(self, root: &Path) -> Result<Vec<DiscoveredType>> {
        self.graph.check_object_version_wire()?;
        let current = self.graph.check_families()?;
        let mut roots = Vec::with_capacity(ROOTS.len());
        for &(format, family) in ROOTS {
            let payload =
                current
                    .get(family)
                    .ok_or_else(|| DiscoveryError::MissingCurrentPayload {
                        family: family.to_string(),
                    })?;
            roots.push(DurableRoot {
                format: format.into(),
                payload,
            });
        }
        CurrentInventory {
            root,
            graph: &self.graph,
            roots,
            descriptions: BTreeMap::new(),
        }
        .compile()
    }
}

impl TryFrom<Graph> for ReleasedGraph {
    type Error = DiscoveryError;
    fn try_from(mut graph: Graph) -> Result<Self> {
        use ProtectionParameter::{DeviceCipher, PasskeyKdf, WrappedDeviceMode};

        graph.released_search_cache()?;
        graph.released_credential_label()?;
        graph.released_genesis_event()?;
        graph.released_signature()?;
        graph.derived(DerivedCodec {
            path: SIGNING_KEY,
            attribute: SIGNING_CODEC,
            links: &[STRING],
        })?;
        let wrapped = format!("{PROTECTED}::WrappedDeviceIdentityV2");
        graph.derived(DerivedCodec {
            path: &wrapped,
            attribute: r#"#[serde(tag = "protection", rename_all = "kebab-case")]"#,
            links: &[],
        })?;
        check_protection_records()?;
        let Some(Ok(signing)) = graph.shapes.get_mut(SIGNING_KEY) else {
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
            graph.derived(DerivedCodec {
                path: &path,
                attribute: r#"#[serde(rename_all = "camelCase", deny_unknown_fields)]"#,
                links: &[],
            })?;
            for &parameter in parameters {
                graph.check_parameter(parameter)?;
            }
            let Some(Ok(shape)) = graph.shapes.remove(&path) else {
                return Err(DiscoveryError::MissingReleasedRecord {
                    path: path.to_string(),
                });
            };
            graph
                .shapes
                .insert(path, Ok(shape.released_record(parameters)?));
        }
        Ok(Self { graph })
    }
}

impl Shape {
    // V2 keeps the protection tag on the enum. Only verified parameter
    // codecs are represented by their wire scalar.
    fn released_record(mut self, parameters: &[ProtectionParameter]) -> Result<Self> {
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
        for &parameter in parameters {
            DerivedCodec::project_parameter(parameter, fields, &mut self.links)?;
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

struct DurableRoot<'a> {
    format: &'a str,
    payload: &'a str,
}

// Only a release-checked graph and its computed current roots reach this stage.
struct CurrentInventory<'a> {
    root: &'a Path,
    graph: &'a Graph,
    roots: Vec<DurableRoot<'a>>,
    descriptions: BTreeMap<String, Value>,
}

impl CurrentInventory<'_> {
    fn durable_paths(&self, root: &DurableRoot<'_>) -> Result<Vec<String>> {
        let graph = self.graph;
        let family = root.format;
        let start = root.payload;
        let mut paths = Vec::new();
        for path in graph.closure(Traversal::DurableRoot(start))? {
            if graph.shape(&path)?.kind == ShapeKind::Enum
                && !graph.versions.contains_key(&path)
                && !graph.frozen_component((start, &path))
            {
                return Err(DiscoveryError::UnregisteredDurableEnum {
                    path: path.to_string(),
                    family: family.to_string(),
                    start: start.to_string(),
                });
            }
            if !graph.predates_directory_registration((family, start, &path))? {
                paths.push(path);
            }
        }
        Ok(paths)
    }

    fn describe(&mut self, dependency: &str) -> Result<Value> {
        if let Some(value) = self.descriptions.get(dependency) {
            return Ok(value.clone());
        }
        let graph = self.graph;
        let archived = graph.archive_path(dependency);
        let sh = graph.shape(dependency)?;
        let custom =
            crate::custom::wire(self.root, archived).map_err(|source| DiscoveryError::Codec {
                path: dependency.to_owned(),
                source,
            })?;
        if graph.handwritten.contains(dependency) && custom.is_none() {
            return Err(DiscoveryError::MissingAdapter {
                dependency: dependency.to_string(),
            });
        }
        serde_model::check_hooks(archived, &sh.definition)?;
        let mut value = serde_model::definition(&sh.definition)?;
        KeyringRename::archive_members(dependency, &mut value)?;
        graph.archive_references(&mut value)?;
        if let Some(name) = archived.rsplit("::").next() {
            value["name"] = name.into();
        }
        if let Some(custom) = custom {
            value["custom"] = custom;
        }
        self.descriptions
            .insert(dependency.to_owned(), value.clone());
        Ok(value)
    }

    fn definitions(&mut self, path: &str) -> Result<BTreeMap<String, Value>> {
        let graph = self.graph;
        let mut definitions = BTreeMap::new();
        for dependency in graph.closure(Traversal::SinglePayload(path))? {
            let archived = graph.archive_path(&dependency);
            if definitions.contains_key(archived) {
                return Err(DiscoveryError::AmbiguousPath {
                    path: archived.to_owned(),
                });
            }
            match graph.versions.get(&dependency) {
                Some(child) if dependency != path => {
                    let id = graph.family(&child.family)?.id;
                    definitions.insert(archived.to_owned(), json!({"versioned": id}));
                    continue;
                }
                Some(_) | None => {}
            }
            definitions.insert(archived.to_owned(), self.describe(&dependency)?);
        }
        Ok(definitions)
    }

    fn compile(mut self) -> Result<Vec<DiscoveredType>> {
        let graph = self.graph;
        let mut families: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        for root in &self.roots {
            for path in self.durable_paths(root)? {
                families.entry(path).or_default().insert(root.format.into());
            }
        }
        let mut payloads = BTreeMap::new();
        for (path, declaration) in &graph.versions {
            let shape = graph.shape(path)?;
            let type_kind = match shape.kind {
                ShapeKind::Enum => TypeKind::Enum,
                ShapeKind::Struct => TypeKind::Struct,
                ShapeKind::TypeAlias => {
                    return Err(DiscoveryError::PayloadKind {
                        path: path.to_string(),
                    });
                }
            };
            let definitions = self.definitions(path)?;
            let codec_error = |source| DiscoveryError::Codec {
                path: path.clone(),
                source,
            };
            let archive_path = graph.archive_path(path);
            let mut wire = json!({"root":archive_path,"definitions":definitions});
            if let Some(tag) = graph.outer_tag(declaration)? {
                wire["envelope"] = tag;
            } else if let Some(namespace) = crate::custom::RecordNamespace(self.root)
                .describe((path, declaration.version))
                .map_err(codec_error)?
            {
                wire["envelope"] = namespace;
            }
            payloads.insert(
                path.as_str(),
                HistoricalPayload {
                    version: declaration.version,
                    archive_path: archive_path.to_owned(),
                    type_kind,
                    wire,
                },
            );
        }
        let mut types = Vec::new();
        for (name, family) in &graph.families {
            let mut members = graph.payloads(name)?;
            if let Some(scalar) = graph.signed_scalar(name)? {
                members.insert(0, scalar);
            }
            let mut historical = Vec::with_capacity(members.len());
            for &member in &members {
                historical.push(
                    payloads
                        .remove(member)
                        .ok_or(DiscoveryError::MissingPayload {
                            member: member.to_owned(),
                        })?,
                );
            }
            let current = historical.pop().ok_or(DiscoveryError::MissingLivePayload)?;
            // A signed ancestor can still reference V1 while a newly written
            // projection reaches this same identity through a family enum.
            let formats = members
                .iter()
                .filter_map(|&member| families.get(member))
                .flatten()
                .cloned()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            types.push(DiscoveredType {
                id: family.id,
                version: current.version,
                rust_type: family.current.clone(),
                archive_path: current.archive_path,
                type_kind: current.type_kind,
                formats,
                wire: current.wire,
                historical,
            });
        }
        Ok(types)
    }
}

#[cfg(test)]
pub(super) struct FixtureRoot<'a> {
    pub root: &'a Path,
    pub graph: &'a Graph,
    pub format: &'a str,
    pub payload: &'a str,
}

#[cfg(test)]
impl FixtureRoot<'_> {
    pub(super) fn inventory(self) -> Result<Vec<DiscoveredType>> {
        CurrentInventory {
            root: self.root,
            graph: self.graph,
            roots: vec![DurableRoot {
                format: self.format,
                payload: self.payload,
            }],
            descriptions: BTreeMap::new(),
        }
        .compile()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn released_descriptors_keep_deferred_compiler_failures() {
        use std::{error::Error, sync::Arc};

        let mut graph = Graph::default();
        for path in [Graph::EVENT_SIGNATURE, SEARCH_ENTRY] {
            graph
                .shapes
                .insert(path.into(), Err(Arc::new(DiscoveryError::IncompleteFields)));
        }
        for result in [graph.released_signature(), graph.released_search_cache()] {
            assert!(matches!(
                result,
                Err(error) if matches!(
                    error.source().and_then(|cause| cause.downcast_ref::<Arc<DiscoveryError>>()).map(Arc::as_ref),
                    Some(DiscoveryError::IncompleteFields)
                )
            ));
        }
    }

    #[test]
    fn only_the_verified_profile_label_keeps_its_published_string_descriptor() -> Result<()> {
        let owner = Graph::PASSKEY_PROFILE;
        let label = Graph::CREDENTIAL_LABEL;
        let profile = |ty: &str| Shape {
            kind: ShapeKind::Struct,
            links: BTreeSet::from([ty.to_owned(), "Observation".into()]),
            definition: json!({
                "kind":"struct","name":"PasskeyAccessProfile",
                "attrs":[r#"#[serde(rename_all = "camelCase", deny_unknown_fields)]"#],
                "body":{"style":"struct","fields":[
                    {"name":"credential_fingerprint","attrs":[],"ty":{"path":ty,"args":null}},
                    {"name":"observation","attrs":[],"ty":{"path":"Observation","args":null}}
                ]}
            }),
        };
        let compiled = |field_attrs: &[&str]| {
            let wrapper = Shape {
                kind: ShapeKind::Struct,
                links: BTreeSet::from([STRING.to_owned()]),
                definition: json!({
                    "kind":"struct","name":"CredentialLabel","attrs":["#[serde(transparent)]"],
                    "body":{"style":"tuple","fields":[
                        {"name":"0","attrs":field_attrs,"ty":{"path":STRING,"args":null}}
                    ]}
                }),
            };
            let codecs = BTreeSet::from([owner.to_owned(), label.to_owned()]);
            Graph {
                shapes: BTreeMap::from([
                    (owner.to_owned(), Ok(profile(label))),
                    (label.to_owned(), Ok(wrapper)),
                ]),
                serializers: codecs.clone(),
                deserializers: codecs,
                ..Graph::default()
            }
        };
        let mut graph = compiled(&[]);
        graph.released_credential_label()?;
        let expected = profile(STRING);
        assert_eq!(graph.shape(owner)?.definition, expected.definition);
        assert_eq!(graph.shape(owner)?.links, expected.links);

        let mut with_hook = compiled(&[r#"#[serde(deserialize_with = "decode")]"#]);
        assert!(matches!(
            with_hook.released_credential_label(),
            Err(DiscoveryError::ReleasedCodec { path }) if path == label
        ));
        Ok(())
    }

    fn search_cache(owner: &str, field: Value) -> Graph {
        let mut graph = Graph::default();
        let entry = Shape {
            kind: ShapeKind::Struct,
            links: BTreeSet::new(),
            definition: json!({
                "kind":"struct","name":"SecretSearchCatalogEntry","attrs":[],
                "body":{"style":"struct","fields":[
                    {"name":"item","attrs":[],"ty":{"primitive":"u32"}},
                    field
                ]}
            }),
        };
        graph.shapes.insert(owner.to_owned(), Ok(entry));
        graph.serializers.insert(owner.to_owned());
        graph.deserializers.insert(owner.to_owned());
        graph
    }

    #[test]
    fn only_the_skipped_search_cache_keeps_its_published_string_descriptor() -> Result<()> {
        let cache = json!({
            "name":"normalized_search_text","attrs":["#[serde(skip)]"],
            "ty":{"path":"secrecy::SecretString","args":null}
        });
        let mut graph = search_cache(SEARCH_ENTRY, cache.clone());
        let mut expected = graph.shape(SEARCH_ENTRY)?.definition.clone();
        expected["body"]["fields"][1]["ty"]["path"] = STRING.into();
        graph.released_search_cache()?;
        assert_eq!(graph.shape(SEARCH_ENTRY)?.definition, expected);

        assert!(
            search_cache("other::SecretSearchCatalogEntry", cache.clone())
                .released_search_cache()
                .is_err()
        );
        for (key, value) in [
            ("name", json!("other_field")),
            ("attrs", json!([])),
            ("attrs", json!(["#[serde(skip_serializing)]"])),
            ("attrs", json!(["#[serde(skip_deserializing)]"])),
            ("attrs", json!(["#[serde(skip)]", "#[serde(default)]"])),
            ("ty", json!({"path":STRING,"args":null})),
            ("ty", json!({"path":"other::SecretString","args":null})),
            ("ty", json!({"path":"secrecy::SecretString","args":[]})),
        ] {
            let mut changed = cache.clone();
            changed[key] = value;
            assert!(
                search_cache(SEARCH_ENTRY, changed)
                    .released_search_cache()
                    .is_err()
            );
        }
        let mut custom = search_cache(SEARCH_ENTRY, cache);
        custom.handwritten.insert(SEARCH_ENTRY.to_owned());
        assert!(custom.released_search_cache().is_err());
        Ok(())
    }

    #[test]
    fn released_protection_tags_survive_but_invalid_scalar_shapes_are_rejected() -> Result<()> {
        check_protection_records()?;
        for mut record in protection_records() {
            let token = record["kdf"]
                .as_str()
                .ok_or(DiscoveryError::MissingProtectionField {
                    parameter: ProtectionParameter::PasskeyKdf,
                })?;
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
        let parameter = ProtectionParameter::PasskeyKdf;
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
        for invalid in [STRING.into(), format!("{PROTECTED}::DeviceCipher")] {
            assert!(matches!(
                shape(invalid).released_record(&[parameter]),
                Err(DiscoveryError::ProtectionFieldType {
                    parameter: ProtectionParameter::PasskeyKdf
                })
            ));
        }
        let mut missing = shape(format!("{PROTECTED}::PasskeyKdf"));
        missing.definition["body"]["fields"][1]["name"] = "PasskeyKdf".into();
        assert!(matches!(
            missing.released_record(&[parameter]),
            Err(DiscoveryError::MissingProtectionField {
                parameter: ProtectionParameter::PasskeyKdf
            })
        ));
        let restored = shape(format!("{PROTECTED}::PasskeyKdf")).released_record(&[parameter])?;
        let descriptor = super::super::serde_model::definition(&restored.definition)?;
        assert_eq!(descriptor["serdeNames"][1]["read"], "kdf");
        assert_eq!(descriptor["body"]["fields"][1]["ty"]["path"], STRING);
        Ok(())
    }
}
