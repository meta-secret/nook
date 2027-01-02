use std::collections::{BTreeMap, BTreeSet};

use nook_app_common::{ObjectId, ObjectVersion};
use serde_json::{Value, json};
use std::path::Path;

use super::{DiscoveryError, ObjectIdError, Result, conversions::Conversion};

pub(super) const OBJECT_VERSION: &str = "nook_app_common::versioned::ObjectVersion";

/// Required members of the version traits, using their exact rustdoc spelling.
#[derive(Clone, Copy, Debug, Eq, PartialEq, strum::EnumString, strum::Display)]
pub enum VersionMember {
    #[strum(serialize = "curr")]
    Curr,
    #[strum(serialize = "ID")]
    Id,
    Current,
    Family,
    #[strum(serialize = "VERSION")]
    Version,
}

#[derive(Clone, Copy, Eq, PartialEq, strum::AsRefStr)]
#[strum(serialize_all = "snake_case")]
pub(super) enum ShapeKind {
    Struct,
    Enum,
    TypeAlias,
}

pub(super) struct Shape {
    pub kind: ShapeKind,
    pub definition: Value,
    pub links: BTreeSet<String>,
}

pub(super) struct Declaration {
    pub family: String,
    pub version: ObjectVersion,
}

pub(super) struct Family {
    pub id: ObjectId,
    pub current: String,
    pub advances: bool,
}

impl Family {
    fn identity(value: &str) -> Result<ObjectId> {
        let invalid = |source| DiscoveryError::UnknownObjectId {
            value: value.to_owned(),
            source,
        };
        let variant = value
            .strip_prefix("ObjectId::")
            .ok_or_else(|| invalid(ObjectIdError::Unqualified))?;
        variant
            .parse::<ObjectId>()
            .map_err(|source| invalid(source.into()))
    }
}

#[derive(Default)]
pub(super) struct Graph {
    pub shapes: BTreeMap<String, std::result::Result<Shape, std::sync::Arc<DiscoveryError>>>,
    pub versions: BTreeMap<String, Declaration>,
    pub families: BTreeMap<String, Family>,
    pub conversions_from: BTreeSet<(String, String)>,
    pub handwritten: BTreeSet<String>,
    pub serializers: BTreeSet<String>,
    pub deserializers: BTreeSet<String>,
    pub derived_deserializers: BTreeSet<String>,
    pub conversions: super::conversions::Conversions,
}

impl Graph {
    // The original archive records the wire scalar. Normalize only the
    // compiler-resolved domain type and only after checking its representation.
    pub(super) fn check_object_version_wire(&self) -> Result<()> {
        let shape = self.shape(OBJECT_VERSION)?;
        let definition = &shape.definition;
        let [field] = array(&definition["body"]["fields"])?.as_slice() else {
            return Err(DiscoveryError::ObjectVersionFieldCount);
        };
        if shape.kind != ShapeKind::Struct
            || definition["attrs"] != json!(["#[serde(transparent)]"])
            || definition["body"]["style"] != "tuple"
            || !array(&field["attrs"])?.is_empty()
            || field["ty"] != json!({"path":"core::num::nonzero::NonZeroU32","args":null})
            || !self.serializers.contains(OBJECT_VERSION)
            || !self.deserializers.contains(OBJECT_VERSION)
            || self.handwritten.contains(OBJECT_VERSION)
        {
            return Err(DiscoveryError::ObjectVersionShape {
                definition: definition.to_string(),
            });
        }
        Ok(())
    }

    pub(super) fn family(&self, path: &str) -> Result<&Family> {
        self.families
            .get(path)
            .ok_or_else(|| DiscoveryError::MissingFamily {
                path: path.to_string(),
            })
    }

    // The payload's declared ObjectVersion determines age and adjacency.
    // The enum establishes membership, regardless of declaration order.
    pub(super) fn payloads(&self, name: &str) -> Result<Vec<&str>> {
        let stem = name
            .rsplit("::")
            .next()
            .and_then(|s| s.strip_suffix("Versions"))
            .ok_or_else(|| DiscoveryError::FamilyName {
                name: name.to_string(),
            })?;
        let shape = self.shape(name)?;
        if shape.kind != ShapeKind::Enum {
            return Err(DiscoveryError::FamilyKind {
                name: name.to_string(),
            });
        }
        let mut payloads = BTreeMap::new();
        for variant in array(&shape.definition["variants"])? {
            let body = &variant["body"];
            let [field] = array(&body["fields"])?.as_slice() else {
                return Err(DiscoveryError::PayloadCount {
                    name: name.to_string(),
                });
            };
            let payload = string(&field["ty"]["path"])?;
            let declaration =
                self.versions
                    .get(payload)
                    .ok_or_else(|| DiscoveryError::UnregisteredPayload {
                        payload: payload.to_string(),
                        name: name.to_string(),
                    })?;
            let version = declaration.version;
            if payloads.insert(version, payload).is_some() {
                return Err(DiscoveryError::DuplicateRevision {
                    version,
                    name: name.to_string(),
                });
            }
            let suffix = format!("V{version}");
            let leaf = payload.rsplit("::").next();
            if body["style"] != "tuple"
                || !field["ty"]["args"].is_null()
                || declaration.family != name
                || string(&variant["name"])? != suffix
                || leaf != Some(format!("{stem}{suffix}").as_str())
            {
                return Err(DiscoveryError::InvalidRevision {
                    version,
                    payload: payload.to_string(),
                    name: name.to_string(),
                });
            }
        }
        Ok(payloads.into_values().collect())
    }

    // The signed checkpoint still embeds this scalar. It must match its
    // archived writer, but it cannot be selected via the projection's tag.
    pub(super) fn signed_scalar(&self, name: &str) -> Result<Option<&'static str>> {
        const SCALAR: &str = "nook_auth2::records::RecordTypeDeclarationV1";
        if self.family(name)?.id != ObjectId::RecordTypeDeclaration {
            return Ok(None);
        }
        match self.versions.get(SCALAR) {
            Some(payload) if payload.family == name && payload.version.get() == 1 => {
                Ok(Some(SCALAR))
            }
            _ => Err(DiscoveryError::MissingSignedDeclaration),
        }
    }

    pub(super) fn check_families(&self) -> Result<BTreeMap<String, &str>> {
        let mut current = BTreeMap::new();
        let mut owned = BTreeSet::new();
        let mut ids = BTreeSet::new();
        // Serde adapters and ordinary domain conversions are outside this set.
        let mut edges = self
            .conversions_from
            .iter()
            .filter(|(from, to)| self.versions.contains_key(from) && self.versions.contains_key(to))
            .map(|(from, to)| (from.as_str(), to.as_str()))
            .collect::<BTreeSet<_>>();
        for (name, family) in &self.families {
            if !ids.insert(family.id) {
                return Err(DiscoveryError::DuplicateFamilyId { id: family.id });
            }
            let payloads = self.payloads(name)?;
            let latest = family.current.as_str();
            if payloads.last().copied() != Some(latest) {
                return Err(DiscoveryError::OutdatedCurrent {
                    name: name.to_string(),
                });
            }
            if payloads.len() > 1 && !family.advances {
                return Err(DiscoveryError::MissingAdvance {
                    name: name.to_string(),
                });
            }
            for (&from, &to) in payloads.iter().zip(payloads.iter().skip(1)) {
                if !edges.remove(&(from, to)) {
                    return Err(DiscoveryError::MissingUpgrade {
                        from: from.to_string(),
                        to: to.to_string(),
                    });
                }
            }
            if let Some(scalar) = self.signed_scalar(name)? {
                if payloads.contains(&scalar) {
                    return Err(DiscoveryError::SignedDeclarationTag);
                }
                owned.insert(scalar);
            }
            owned.extend(payloads);
            let stem = latest
                .strip_suffix(&format!("V{}", self.versions[latest].version))
                .ok_or_else(|| DiscoveryError::CurrentName {
                    latest: latest.to_string(),
                })?;
            if let Some(other) = current.insert(stem.to_owned(), latest) {
                return Err(DiscoveryError::ConflictingFamily {
                    name: name.to_string(),
                    other: other.to_string(),
                });
            }
        }
        if let Some((from, to)) = edges.first() {
            return Err(DiscoveryError::ForeignConversion {
                from: from.to_string(),
                to: to.to_string(),
            });
        }
        if let Some(path) = self
            .versions
            .keys()
            .find(|path| !owned.contains(path.as_str()))
        {
            return Err(DiscoveryError::UnownedPayload {
                path: path.to_string(),
            });
        }
        Ok(current)
    }

    // The original 1.0.0 archive predates the explicit suffix. Restore only
    // the qualified name of a checked family member at that exact revision.
    pub(super) fn archive_path<'a>(&self, path: &'a str) -> &'a str {
        let published = super::keyring::published_path(path);
        match self.versions.get(path) {
            Some(payload) if payload.version.get() == 1 => {
                published.strip_suffix("V1").unwrap_or(published)
            }
            _ => published,
        }
    }

    // A Rustdoc field type can contain paths inside generic arguments.
    // Leave field names, Serde attributes, variants and codec samples alone.
    pub(super) fn archive_references(&self, ty: &mut Value) -> Result<()> {
        match ty {
            Value::Object(fields) => {
                if let Some(Value::String(path)) = fields.get("path")
                    && self.families.contains_key(path)
                {
                    if fields.len() != 2 || fields.get("args") != Some(&Value::Null) {
                        return Err(DiscoveryError::GenericFamily {
                            path: path.to_string(),
                        });
                    }
                    let id = self.tagged_family(path)?.id;
                    *ty = json!({"nested": id, "encoding": "{version:Vn,data}"});
                    return Ok(());
                }
                if let Some(Value::String(path)) = fields.get_mut("path") {
                    if path == OBJECT_VERSION {
                        if fields.len() != 2 || fields.get("args") != Some(&Value::Null) {
                            return Err(DiscoveryError::ObjectVersionArguments);
                        }
                        *ty = json!({"primitive":"u32"});
                        return Ok(());
                    }
                    *path = self.archive_path(path).to_owned();
                }
                for child in fields.values_mut() {
                    self.archive_references(child)?;
                }
            }
            Value::Array(children) => {
                for child in children {
                    self.archive_references(child)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

struct Doc<'a>(&'a Value, &'a Path);
impl Doc<'_> {
    fn index(&self, id: &Value) -> Result<&Value> {
        self.0["index"]
            .get(id.to_string())
            .ok_or_else(|| DiscoveryError::MissingRustdocItem { id: id.to_string() })
    }
    // Rustdoc omits paths for some items. An entry it did emit must be well formed.
    fn listed_path(&self, id: &Value) -> Result<Option<String>> {
        let paths = self.0["paths"]
            .as_object()
            .ok_or(DiscoveryError::RustdocFormat)?;
        let Some(entry) = paths.get(&id.to_string()) else {
            return Ok(None);
        };
        let parts = array(&entry["path"])?;
        let components = parts.iter().map(string).collect::<Result<Vec<_>>>()?;
        Ok(Some(components.join("::")))
    }
    fn path(&self, id: &Value) -> Result<String> {
        self.listed_path(id)?
            .ok_or(DiscoveryError::UnlistedRustdocPath)
    }
    // The conversion index also sees foreign references without a canonical
    // type. A required Serde conversion must still resolve through that index.
    fn conversion_type(&self, ty: &Value, links: &mut BTreeSet<String>) -> Result<Option<Value>> {
        match self.ty(ty, links) {
            Ok(value) => Ok(Some(value)),
            Err(
                DiscoveryError::UnlistedRustdocPath | DiscoveryError::UnsupportedCompilerReference,
            ) => Ok(None),
            Err(error) => Err(error),
        }
    }
    fn ty(&self, ty: &Value, links: &mut BTreeSet<String>) -> Result<Value> {
        if let Some(reference) = ty.get("resolved_path") {
            let path = self.path(&reference["id"])?;
            links.insert(path.clone());
            return Ok(json!({"path":path,"args":self.ty(&reference["args"],links)?}));
        }
        match ty {
            Value::Object(obj) => {
                let mut out = serde_json::Map::new();
                for (k, v) in obj {
                    if k == "id" {
                        return Err(DiscoveryError::UnsupportedCompilerReference);
                    }
                    out.insert(k.clone(), self.ty(v, links)?);
                }
                Ok(Value::Object(out))
            }
            Value::Array(seq) => Ok(Value::Array(
                seq.iter()
                    .map(|it| self.ty(it, links))
                    .collect::<Result<_>>()?,
            )),
            other => Ok(other.clone()),
        }
    }
    fn fields(&self, kind: &Value, links: &mut BTreeSet<String>) -> Result<Value> {
        if matches!(kind.as_str(), Some("unit" | "plain")) {
            return Ok(json!({"style":"unit","fields":[]}));
        }
        let (style, fields) = if let Some(tuple) = kind.get("tuple") {
            ("tuple", array(tuple)?)
        } else {
            let body = kind
                .get("plain")
                .or_else(|| kind.get("struct"))
                .ok_or(DiscoveryError::UnknownFieldShape)?;
            if body["has_stripped_fields"] != false {
                return Err(DiscoveryError::IncompleteFields);
            }
            ("struct", array(&body["fields"])?)
        };
        let fields=fields.iter().map(|id| {
            let field=self.index(id)?;
            let ty=field["inner"].get("struct_field").ok_or(DiscoveryError::ExpectedField)?;
            let attrs=serde_attrs(field)?;
            // A field skipped in both directions has no serialized children.
            let ignored = super::serde_model::skipped(&attrs)?;
            let mut transient=BTreeSet::new();
            Ok(json!({"name":field["name"],"attrs":attrs,"ty":self.ty(ty,if ignored {&mut transient} else {links})?}))
        }).collect::<Result<Vec<_>>>()?;
        Ok(json!({"style":style,"fields":fields}))
    }
    fn shape(&self, item: &Value, kind: ShapeKind) -> Result<Shape> {
        let mut links = BTreeSet::new();
        let inner = &item["inner"][kind.as_ref()];
        let mut definition =
            json!({"kind":kind.as_ref(),"name":item["name"],"attrs":serde_attrs(item)?});
        match kind {
            ShapeKind::Struct => definition["body"] = self.fields(&inner["kind"], &mut links)?,
            ShapeKind::Enum => {
                if inner["has_stripped_variants"] != false {
                    return Err(DiscoveryError::IncompleteVariants);
                }
                let variants=array(&inner["variants"])?.iter().map(|id| {
                    let v=self.index(id)?;
                    let attrs=serde_attrs(v)?;
                    let mut transient=BTreeSet::new();
                    let selected=if super::serde_model::skipped(&attrs)? {&mut transient} else {&mut links};
                    let body=self.fields(&v["inner"]["variant"]["kind"],selected)?;
                    Ok(json!({"name":v["name"],"attrs":attrs,"body":body,"discriminant":v["inner"]["variant"]["discriminant"]}))
                }).collect::<Result<Vec<_>>>()?;
                definition["variants"] = Value::Array(variants);
            }
            ShapeKind::TypeAlias => definition["ty"] = self.ty(&inner["type"], &mut links)?,
        }
        Ok(Shape {
            kind,
            definition,
            links,
        })
    }
    fn read_impl(&self, graph: &mut Graph, item: &Value) -> Result<()> {
        let imp = &item["inner"]["impl"];
        if imp["trait"].is_null() {
            return Ok(());
        }
        let Some(path) = self.listed_path(&imp["trait"]["id"])? else {
            return Ok(());
        };
        if imp["blanket_impl"].is_null()
            && matches!(
                path.as_str(),
                "core::convert::From" | "core::convert::TryFrom" | "core::convert::Into"
            )
        {
            let input = &imp["trait"]["args"]["angle_bracketed"]["args"][0]["type"];
            let receiver = &imp["for"];
            let mut receiver_links = BTreeSet::new();
            let mut input_links = BTreeSet::new();
            if let (Some(canon_receiver), Some(canon_input)) = (
                self.conversion_type(receiver, &mut receiver_links)?,
                self.conversion_type(input, &mut input_links)?,
            ) {
                match path.as_str() {
                    "core::convert::From" => {
                        if canon_input["args"].is_null()
                            && canon_receiver["args"].is_null()
                            && let (Some(from), Some(to)) = (
                                canon_input["path"].as_str(),
                                canon_receiver["path"].as_str(),
                            )
                        {
                            graph
                                .conversions_from
                                .insert((from.to_owned(), to.to_owned()));
                        }
                        graph.conversions.record(
                            &canon_receiver,
                            Conversion::From,
                            input,
                            &canon_input,
                            input_links,
                        );
                        graph.conversions.record(
                            &canon_input,
                            Conversion::Into,
                            receiver,
                            &canon_receiver,
                            receiver_links,
                        );
                    }
                    "core::convert::TryFrom" => graph.conversions.record(
                        &canon_receiver,
                        Conversion::TryFrom,
                        input,
                        &canon_input,
                        input_links,
                    ),
                    _ => graph.conversions.record(
                        &canon_receiver,
                        Conversion::Into,
                        input,
                        &canon_input,
                        input_links,
                    ),
                }
            }
            return Ok(());
        }
        match path.as_str() {
            "serde_core::ser::Serialize" | "serde_core::de::Deserialize" => {
                let Some(owner) = self.listed_path(&imp["for"]["resolved_path"]["id"])? else {
                    return Ok(());
                };
                match path.as_str() {
                    "serde_core::ser::Serialize" => graph.serializers.insert(owner.clone()),
                    _ => graph.deserializers.insert(owner.clone()),
                };
                match array(&item["attrs"])?
                    .iter()
                    .find(|attr| *attr == "automatically_derived")
                {
                    Some(_) if path == "serde_core::de::Deserialize" => {
                        graph.derived_deserializers.insert(owner);
                    }
                    Some(_) => {}
                    None => {
                        graph.handwritten.insert(owner);
                    }
                }
                return Ok(());
            }
            _ => {}
        }
        if !matches!(
            path.as_str(),
            "nook_app_common::versioned::VersionFamily" | "nook_app_common::versioned::Versioned"
        ) {
            return Ok(());
        }
        let owner = self.path(&imp["for"]["resolved_path"]["id"])?;
        if !array(&imp["generics"]["params"])?.is_empty() {
            return Err(DiscoveryError::GenericImplementation {
                owner: owner.to_string(),
            });
        }
        let members = array(&imp["items"])?
            .iter()
            .map(|id| self.index(id))
            .collect::<Result<Vec<_>>>()?;
        let member = |name: VersionMember| {
            members
                .iter()
                // Only the requested member matters. The impl also contains unrelated methods.
                .find(|item| {
                    item["name"].as_str().map(str::parse::<VersionMember>) == Some(Ok(name))
                })
                .copied()
                .ok_or_else(|| DiscoveryError::MissingMember {
                    name,
                    owner: owner.to_string(),
                })
        };
        match path.as_str() {
            "nook_app_common::versioned::VersionFamily" => {
                member(VersionMember::Curr)?;
                if members.iter().any(|item| item["name"] == "CURRENT") {
                    return Err(DiscoveryError::ExplicitCurrentVersion {
                        owner: owner.to_string(),
                    });
                }
                let id = Family::identity(string(
                    &member(VersionMember::Id)?["inner"]["assoc_const"]["value"],
                )?)?;
                let selected = &member(VersionMember::Current)?["inner"]["assoc_type"]["type"]["resolved_path"];
                if !selected["args"].is_null() {
                    return Err(DiscoveryError::GenericCurrent {
                        owner: owner.to_string(),
                    });
                }
                let current = self.path(&selected["id"])?;
                let advances = members.iter().any(|item| {
                    item["name"] == "advance" && item["inner"]["function"]["has_body"] == true
                });
                if graph
                    .families
                    .insert(
                        owner.clone(),
                        Family {
                            id,
                            current,
                            advances,
                        },
                    )
                    .is_some()
                {
                    return Err(DiscoveryError::DuplicateFamily {
                        owner: owner.to_string(),
                    });
                }
            }
            _ => {
                let family = self.path(
                    &member(VersionMember::Family)?["inner"]["assoc_type"]["type"]["resolved_path"]
                        ["id"],
                )?;
                let version = self.version((item, member(VersionMember::Version)?))?;
                let declaration = Declaration { family, version };
                if graph.versions.insert(owner.clone(), declaration).is_some() {
                    return Err(DiscoveryError::DuplicateImplementation {
                        owner: owner.to_string(),
                    });
                }
            }
        }
        Ok(())
    }

    fn version(&self, membership: (&Value, &Value)) -> Result<ObjectVersion> {
        let (owner, item) = membership;
        let reference = &item["inner"]["assoc_const"]["type"]["resolved_path"];
        if !reference.is_object()
            || self.path(&reference["id"])? != OBJECT_VERSION
            || !reference["args"].is_null()
        {
            return Err(DiscoveryError::VersionType);
        }
        let implementation: super::source_span::SourceSpan =
            serde_json::from_value(owner["span"].clone())?;
        let member = serde_json::from_value(item["span"].clone())?;
        implementation.revision((self.1, member))
    }
}

pub(super) fn add_document(graph: &mut Graph, input: (&Value, &Path)) -> Result<()> {
    let (value, workspace) = input;
    if value["format_version"] != 61 || value["includes_private"] != true {
        return Err(DiscoveryError::RustdocFormat);
    }
    let doc = Doc(value, workspace);
    for item in value["index"]
        .as_object()
        .ok_or(DiscoveryError::MissingIndex)?
        .values()
    {
        if item["crate_id"] != 0 {
            continue;
        }
        if item["inner"].get("impl").is_some() {
            doc.read_impl(graph, item)?;
            continue;
        }
        for kind in [ShapeKind::Enum, ShapeKind::Struct, ShapeKind::TypeAlias] {
            if item["inner"].get(kind.as_ref()).is_none() {
                continue;
            }
            let Some(path) = doc.listed_path(&item["id"])? else {
                continue;
            };
            if graph
                .shapes
                .insert(path.clone(), doc.shape(item, kind).map_err(Into::into))
                .is_some()
            {
                return Err(DiscoveryError::AmbiguousPath {
                    path: path.to_string(),
                });
            }
        }
    }
    Ok(())
}

pub(super) fn array(value: &Value) -> Result<&Vec<Value>> {
    value.as_array().ok_or(DiscoveryError::ExpectedList)
}
pub(super) fn string(value: &Value) -> Result<&str> {
    value.as_str().ok_or(DiscoveryError::ExpectedString)
}
fn serde_attrs(item: &Value) -> Result<Vec<String>> {
    Ok(array(&item["attrs"])?
        .iter()
        .filter_map(|v| v["other"].as_str())
        .filter(|s| s.starts_with("#[serde("))
        .map(str::to_owned)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_local_path_survives_document_context() -> Result<()> {
        use std::{error::Error, sync::Arc};

        let workspace = tempfile::tempdir()?;
        let file = workspace.path().join("fixture.json");
        let facts = json!({
            "format_version":61, "includes_private":true,
            "paths":{"1":{"path":["fixture",1]}},
            "index":{"1":{"id":1,"crate_id":0,"attrs":[],"inner":{"struct":{"kind":"unit"}}}}
        });
        std::fs::write(&file, serde_json::to_vec(&facts)?)?;
        let document = crate::discovery::compiler::Document {
            workspace: workspace.path().to_owned(),
            file,
        };
        assert!(matches!(
            Graph::default().add_documents(vec![document]),
            Err(error @ DiscoveryError::Document { .. }) if matches!(
                error.source().and_then(|cause| cause.downcast_ref::<Arc<DiscoveryError>>()).map(Arc::as_ref),
                Some(DiscoveryError::ExpectedString)
            )
        ));
        Ok(())
    }

    #[test]
    fn optional_inventory_paths_must_be_valid_when_listed() -> Result<()> {
        use serde::Serialize;

        #[derive(Serialize)]
        struct Paths {
            #[serde(rename = "1", skip_serializing_if = "Option::is_none")]
            subject: Option<MalformedPath>,
            #[serde(rename = "2")]
            serializer: SerializerPath,
        }
        #[derive(Serialize)]
        struct MalformedPath {
            path: &'static str,
        }
        #[derive(Serialize)]
        struct SerializerPath {
            path: [&'static str; 3],
        }

        for inner in [
            json!({"struct":{"kind":"unit"}}),
            json!({"impl":{"trait":{"id":1}}}),
            json!({"impl":{"trait":{"id":2},"for":{"resolved_path":{"id":1}}}}),
        ] {
            let document = |subject| -> Result<Value> {
                let paths = serde_json::to_value(Paths {
                    subject,
                    serializer: SerializerPath {
                        path: ["serde_core", "ser", "Serialize"],
                    },
                })?;
                Ok(json!({
                    "format_version":61, "includes_private":true,
                    "paths":paths,
                    "index":{"1":{"id":1,"crate_id":0,"attrs":[],"inner":inner}}
                }))
            };
            let absent = document(None)?;
            let mut graph = Graph::default();
            add_document(&mut graph, (&absent, Path::new(".")))?;
            assert!(graph.shapes.is_empty() && graph.serializers.is_empty());
            let malformed = document(Some(MalformedPath { path: "fixture" }))?;
            assert!(matches!(
                add_document(&mut Graph::default(), (&malformed, Path::new("."))),
                Err(DiscoveryError::ExpectedList)
            ));
        }
        Ok(())
    }

    #[test]
    fn conversions_propagate_malformed_receiver_and_input_paths() -> Result<()> {
        let facts = json!({"paths":{
            "1":{"path":["core","convert","From"]},
            "2":{"path":["fixture","Payload"]},
            "3":{"path":["fixture",1]},
            "4":{"path":null}
        }});
        let doc = Doc(&facts, Path::new("."));
        let read = |receiver: &Value, input: &Value| {
            let item = json!({"inner":{"impl":{
                "trait":{"id":1,"args":{"angle_bracketed":{"args":[{"type":input}]}}},
                "for":receiver
            }}});
            doc.read_impl(&mut Graph::default(), &item)
        };
        let owner = json!({"resolved_path":{"id":2}});
        let malformed = json!({"resolved_path":{"id":3}});
        let foreign = json!({"qualified_path":{"trait":{"id":5}}});
        let unlisted = json!({"resolved_path":{"id":6}});
        read(&owner, &foreign)?;
        read(&unlisted, &owner)?;
        for other in [&owner, &foreign, &unlisted] {
            assert!(matches!(
                read(&malformed, other),
                Err(DiscoveryError::ExpectedString)
            ));
            assert!(matches!(
                read(other, &malformed),
                Err(DiscoveryError::ExpectedString)
            ));
        }
        let nested = json!({"tuple":[{"resolved_path":{"id":4}}]});
        assert!(matches!(
            read(&owner, &nested),
            Err(DiscoveryError::ExpectedList)
        ));
        Ok(())
    }

    #[test]
    fn signed_checkpoint_scalar_is_checked_without_exposing_a_v1_tag() -> Result<()> {
        let name = "nook_auth2::records::RecordTypeDeclarationVersions";
        let scalar = "nook_auth2::records::RecordTypeDeclarationV1";
        let current = "nook_auth2::records::RecordTypeDeclarationV2";
        let mut graph = Graph::default();
        graph.families.insert(
            name.into(),
            Family {
                id: ObjectId::RecordTypeDeclaration,
                current: current.into(),
                advances: false,
            },
        );
        let variant = |version, path: &str| {
            json!({
                "name": format!("V{version}"),
                "body": {"style":"tuple","fields":[{"ty":{"path":path,"args":null}}]}
            })
        };
        let family = |variants: Vec<Value>| {
            Ok(Shape {
                definition: json!({"variants":variants}),
                links: BTreeSet::new(),
                kind: ShapeKind::Enum,
            })
        };
        graph
            .shapes
            .insert(name.into(), family(vec![variant(2, current)]));
        for (path, number) in [(current, 2), (scalar, 1)] {
            graph.versions.insert(
                path.into(),
                Declaration {
                    family: name.into(),
                    version: ObjectVersion::new(number),
                },
            );
        }
        graph.check_families()?;
        assert_eq!(graph.payloads(name)?, [current]);
        assert_eq!(graph.signed_scalar(name)?, Some(scalar));
        graph.shapes.insert(
            name.into(),
            family(vec![variant(1, scalar), variant(2, current)]),
        );
        graph
            .families
            .get_mut(name)
            .ok_or_else(|| DiscoveryError::MissingFamily { path: name.into() })?
            .advances = true;
        graph
            .conversions_from
            .insert((scalar.into(), current.into()));
        assert!(matches!(
            graph.check_families(),
            Err(DiscoveryError::SignedDeclarationTag)
        ));
        Ok(())
    }

    #[test]
    fn the_transparent_version_scalar_keeps_its_archived_integer_shape() -> Result<()> {
        let graph = Graph::default();
        let mut wire = json!([{"path":OBJECT_VERSION,"args":null},{"path":"foreign::ObjectVersion","args":null}]);
        graph.archive_references(&mut wire)?;
        assert_eq!(wire[0], json!({"primitive":"u32"}));
        assert_eq!(wire[1]["path"], "foreign::ObjectVersion");
        let mut generic = json!({"path":OBJECT_VERSION,"args":{"angle_bracketed":[] }});
        assert!(graph.archive_references(&mut generic).is_err());
        for revision in [ObjectVersion::new(1), ObjectVersion::new(u32::MAX)] {
            let encoded = serde_json::to_value(revision)?;
            assert_eq!(encoded, json!(revision.get()));
            assert_eq!(serde_json::from_value::<ObjectVersion>(encoded)?, revision);
        }
        assert!(serde_json::from_value::<ObjectVersion>(json!(0)).is_err());
        Ok(())
    }

    #[test]
    fn a_concrete_positive_integer_and_known_family_id_are_required() -> Result<()> {
        let facts = json!({"paths":{
            "1":{"path":["nook_app_common","versioned","ObjectVersion"]},
            "2":{"path":["other","versioned","ObjectVersion"]}
        }});
        let doc = Doc(&facts, Path::new("."));
        for ty in [
            json!({"primitive":"u32"}),
            json!({"resolved_path":{"id":2,"args":null}}),
        ] {
            let item = json!({"inner":{"assoc_const":{"type":ty,"value":"_"}}});
            let error = doc
                .version((&Value::Null, &item))
                .expect_err("foreign type");
            assert!(error.to_string().contains("nook_app_common::ObjectVersion"));
        }
        for value in ["ObjectId::Unknown", "Other::VaultEvent", "vault-event"] {
            assert!(Family::identity(value).is_err());
        }
        Ok(())
    }

    #[test]
    fn unknown_object_variant_keeps_the_variant_parser_failure() {
        use std::error::Error;
        assert!(matches!(
            Family::identity("ObjectId::Unknown"),
            Err(error @ DiscoveryError::UnknownObjectId { .. })
                if error.to_string() == "expected a known ObjectId variant, got ObjectId::Unknown"
                    && error.source().and_then(Error::source).is_some_and(|cause| cause.is::<strum::ParseError>())
        ));
    }

    #[test]
    fn rustdoc_member_names_are_case_sensitive() {
        let facts = json!({
            "paths":{
                "1":{"path":["nook_app_common","versioned","VersionFamily"]},
                "2":{"path":["example","Family"]}
            },
            "index":{"3":{"name":"curr"},"4":{"name":"Id"}}
        });
        let implementation = json!({"inner":{"impl":{
            "trait":{"id":1},"for":{"resolved_path":{"id":2}},
            "generics":{"params":[]},"items":[3,4]
        }}});
        let doc = Doc(&facts, Path::new("."));
        assert!(matches!(
            doc.read_impl(&mut Graph::default(), &implementation),
            Err(DiscoveryError::MissingMember { name: VersionMember::Id, owner }) if owner == "example::Family"
        ));
    }

    #[test]
    fn incomplete_or_unknown_compiler_facts_block_inventory() {
        let raw = json!({"format_version":61,"includes_private":false});
        assert!(add_document(&mut Graph::default(), (&raw, Path::new("."))).is_err());
        let doc = Doc(&raw, Path::new("."));
        let mut links = BTreeSet::new();
        assert!(
            doc.fields(
                &json!({"plain":{"has_stripped_fields":true,"fields":[]}}),
                &mut links
            )
            .is_err()
        );
        assert!(
            doc.fields(&json!({"future_layout":[]}), &mut links)
                .is_err()
        );
        assert!(
            doc.ty(&json!({"future_ref":{"id":47}}), &mut links)
                .is_err()
        );
        assert!(
            doc.ty(&json!({"resolved_path":{"id":88}}), &mut links)
                .is_err()
        );
        let en =
            json!({"attrs":[],"name":"Private","inner":{"enum":{"has_stripped_variants":true}}});
        assert!(doc.shape(&en, ShapeKind::Enum).is_err());
    }
}
