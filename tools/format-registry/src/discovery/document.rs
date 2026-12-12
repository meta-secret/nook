use std::collections::{BTreeMap, BTreeSet};

use nook_app_common::{ObjectId, ObjectVersion};
use serde_json::{Value, json};
use std::path::Path;

use super::{Result, err};

pub(super) const OBJECT_VERSION: &str = "nook_app_common::versioned::ObjectVersion";

pub(super) struct Shape {
    pub kind: String,
    pub definition: Value,
    pub links: BTreeSet<Link>,
}

#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum Link {
    Concrete(String),
    Nested(String),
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
        value
            .strip_prefix("ObjectId::")
            .and_then(|variant| variant.parse().ok())
            .ok_or_else(|| err(format!("expected a known ObjectId variant, got {value}")))
    }
}

#[derive(Default)]
pub(super) struct Graph {
    pub shapes: BTreeMap<String, Result<Shape>>,
    pub versions: BTreeMap<String, Declaration>,
    pub families: BTreeMap<String, Family>,
    pub conversions_from: BTreeSet<(String, String)>,
    pub nested_readers: BTreeMap<String, BTreeSet<String>>,
    pub handwritten: BTreeSet<String>,
    pub derived_writers: BTreeSet<String>,
    pub serializers: BTreeSet<String>,
    pub deserializers: BTreeSet<String>,
    pub conversions: super::conversions::Conversions,
}

impl Graph {
    // The original archive records the wire scalar. Normalize only the
    // compiler-resolved domain type and only after checking its representation.
    pub(super) fn check_object_version_wire(&self) -> Result<()> {
        let shape = self.shape(OBJECT_VERSION)?;
        let definition = &shape.definition;
        let [field] = array(&definition["body"]["fields"])?.as_slice() else {
            return Err(err("expected one ObjectVersion field"));
        };
        if shape.kind != "struct"
            || definition["attrs"] != json!(["#[serde(transparent)]"])
            || definition["body"]["style"] != "tuple"
            || !array(&field["attrs"])?.is_empty()
            || field["ty"] != json!({"path":"core::num::nonzero::NonZeroU32","args":null})
            || !self.derived_writers.contains(OBJECT_VERSION)
            || !self.deserializers.contains(OBJECT_VERSION)
            || self.handwritten.contains(OBJECT_VERSION)
        {
            return Err(err(format!(
                "expected transparent NonZeroU32 ObjectVersion, found {definition}"
            )));
        }
        Ok(())
    }

    pub(super) fn family(&self, path: &str) -> Result<&Family> {
        self.families
            .get(path)
            .ok_or_else(|| err(format!("missing family {path}")))
    }

    // Preserve compiler declaration order. Never sort the variants or infer
    // missing revisions from a suffix, the current type or an archived list.
    pub(super) fn payloads(&self, name: &str) -> Result<Vec<&str>> {
        let stem = name
            .rsplit("::")
            .next()
            .and_then(|s| s.strip_suffix("Versions"))
            .ok_or_else(|| err(format!("expected a named version family at {name}")))?;
        let shape = self.shape(name)?;
        if shape.kind != "enum" {
            return Err(err(format!("expected a version enum at {name}")));
        }
        let mut payloads = Vec::new();
        let mut previous = None;
        for variant in array(&shape.definition["variants"])? {
            let body = &variant["body"];
            let [field] = array(&body["fields"])?.as_slice() else {
                return Err(err(format!("expected one payload per variant of {name}")));
            };
            let payload = string(&field["ty"]["path"])?;
            let declaration = self
                .versions
                .get(payload)
                .ok_or_else(|| err(format!("unregistered payload {payload} in {name}")))?;
            let version = declaration.version;
            let suffix = format!("V{version}");
            let leaf = payload.rsplit("::").next();
            if body["style"] != "tuple"
                || !field["ty"]["args"].is_null()
                || declaration.family != name
                || previous.is_some_and(|prior| prior >= version)
                || string(&variant["name"])? != suffix
                || leaf != Some(format!("{stem}{suffix}").as_str())
            {
                return Err(err(format!(
                    "invalid revision {version} for {payload} in {name}"
                )));
            }
            previous = Some(version);
            payloads.push(payload);
        }
        Ok(payloads)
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
                return Err(err(format!("duplicate family ID {}", family.id.wire_id())));
            }
            let payloads = self.payloads(name)?;
            let latest = family.current.as_str();
            if payloads.last().copied() != Some(latest) {
                return Err(err(format!(
                    "{name} must select its final variant as Current"
                )));
            }
            if payloads.len() > 1 && !family.advances {
                return Err(err(format!("missing advance implementation for {name}")));
            }
            for (&from, &to) in payloads.iter().zip(payloads.iter().skip(1)) {
                if !edges.remove(&(from, to)) {
                    return Err(err(format!("missing adjacent From<{from}> for {to}")));
                }
            }
            owned.extend(payloads);
            let stem = latest
                .strip_suffix(&format!("V{}", self.versions[latest].version))
                .ok_or_else(|| err(format!("unexpected current name {latest}")))?;
            if let Some(other) = current.insert(stem.to_owned(), latest) {
                return Err(err(format!("duplicate family {name} for {other}")));
            }
        }
        if let Some((from, to)) = edges.first() {
            return Err(err(format!(
                "non-adjacent or foreign conversion From<{from}> for {to}"
            )));
        }
        if let Some(path) = self
            .versions
            .keys()
            .find(|path| !owned.contains(path.as_str()))
        {
            return Err(err(format!("no family owns {path}")));
        }
        Ok(current)
    }

    // The original 1.0.0 archive predates the explicit suffix. Restore only
    // the qualified name of a checked family member at that exact revision.
    pub(super) fn archive_path<'a>(&self, path: &'a str) -> &'a str {
        match self.versions.get(path) {
            Some(payload) if payload.version.get() == 1 => path.strip_suffix("V1").unwrap_or(path),
            _ => path,
        }
    }

    // A Rustdoc field type can contain paths inside generic arguments.
    // Leave field names, Serde attributes, variants and codec samples alone.
    pub(super) fn archive_references(&self, ty: &mut Value) -> Result<()> {
        match ty {
            Value::Object(fields) => {
                if let Some(Value::String(name)) = fields.get_mut("nested") {
                    let id = self.nested_family(name)?.id;
                    *ty = json!({"nested": id.wire_id(), "encoding": "[version,payload]"});
                    return Ok(());
                }
                if let Some(Value::String(path)) = fields.get_mut("path") {
                    if path == OBJECT_VERSION {
                        if fields.len() != 2 || fields.get("args") != Some(&Value::Null) {
                            return Err(err("unexpected ObjectVersion arguments"));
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
            .ok_or_else(|| err(format!("missing private rustdoc item {id}")))
    }
    fn path(&self, id: &Value) -> Result<String> {
        let parts = array(&self.0["paths"][id.to_string()]["path"])?;
        Ok(parts
            .iter()
            .map(string)
            .collect::<Result<Vec<_>>>()?
            .join("::"))
    }
    fn ty(&self, ty: &Value, links: &mut BTreeSet<Link>) -> Result<Value> {
        if let Some(reference) = ty.get("resolved_path") {
            let path = self.path(&reference["id"])?;
            if path == "nook_app_common::versioned::nested::Nested" {
                let args = &reference["args"]["angle_bracketed"];
                let [family] = array(&args["args"])?.as_slice() else {
                    return Err(err("Nested requires exactly one concrete family"));
                };
                let family = &family["type"]["resolved_path"];
                if !family["args"].is_null() || !array(&args["constraints"])?.is_empty() {
                    return Err(err("Nested requires a concrete family"));
                }
                let name = self.path(&family["id"])?;
                links.insert(Link::Nested(name.clone()));
                return Ok(json!({"nested": name}));
            }
            links.insert(Link::Concrete(path.clone()));
            return Ok(json!({"path":path,"args":self.ty(&reference["args"],links)?}));
        }
        match ty {
            Value::Object(obj) => {
                let mut out = serde_json::Map::new();
                for (k, v) in obj {
                    if k == "id" {
                        return Err(err("unsupported compiler reference inside durable type"));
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
    fn fields(&self, kind: &Value, links: &mut BTreeSet<Link>) -> Result<Value> {
        if matches!(kind.as_str(), Some("unit" | "plain")) {
            return Ok(json!({"style":"unit","fields":[]}));
        }
        let (style, fields) = if let Some(tuple) = kind.get("tuple") {
            ("tuple", array(tuple)?)
        } else {
            let body = kind
                .get("plain")
                .or_else(|| kind.get("struct"))
                .ok_or_else(|| err("unknown rustdoc field shape"))?;
            if body["has_stripped_fields"] != false {
                return Err(err("incomplete private field inventory"));
            }
            ("struct", array(&body["fields"])?)
        };
        let fields=fields.iter().map(|id| {
            let field=self.index(id)?;
            let ty=field["inner"].get("struct_field").ok_or_else(||err("expected rustdoc field"))?;
            let attrs=serde_attrs(field)?;
            // A field skipped in both directions has no serialized children.
            let ignored = super::serde_model::skipped(&attrs)?;
            let mut transient=BTreeSet::new();
            Ok(json!({"name":field["name"],"attrs":attrs,"ty":self.ty(ty,if ignored {&mut transient} else {links})?}))
        }).collect::<Result<Vec<_>>>()?;
        Ok(json!({"style":style,"fields":fields}))
    }
    fn shape(&self, item: &Value, kind: &str) -> Result<Shape> {
        let mut links = BTreeSet::new();
        let inner = &item["inner"][kind];
        let mut definition = json!({"kind":kind,"name":item["name"],"attrs":serde_attrs(item)?});
        match kind {
            "struct" => definition["body"] = self.fields(&inner["kind"], &mut links)?,
            "enum" => {
                if inner["has_stripped_variants"] != false {
                    return Err(err("incomplete private enum inventory"));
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
            "type_alias" => definition["ty"] = self.ty(&inner["type"], &mut links)?,
            _ => return Err(err("unexpected model kind")),
        }
        Ok(Shape {
            kind: kind.to_owned(),
            definition,
            links,
        })
    }
    fn read_impl(&self, graph: &mut Graph, item: &Value) -> Result<()> {
        let imp = &item["inner"]["impl"];
        if imp["trait"].is_null() {
            return Ok(());
        }
        let Ok(path) = self.path(&imp["trait"]["id"]) else {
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
            if let (Ok(canon_receiver), Ok(canon_input)) = (
                self.ty(receiver, &mut receiver_links),
                self.ty(input, &mut input_links),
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
                            "from",
                            input,
                            &canon_input,
                            input_links,
                        );
                        graph.conversions.record(
                            &canon_input,
                            "into",
                            receiver,
                            &canon_receiver,
                            receiver_links,
                        );
                    }
                    "core::convert::TryFrom" => graph.conversions.record(
                        &canon_receiver,
                        "try_from",
                        input,
                        &canon_input,
                        input_links,
                    ),
                    _ => graph.conversions.record(
                        &canon_receiver,
                        "into",
                        input,
                        &canon_input,
                        input_links,
                    ),
                }
            }
            return Ok(());
        }
        if matches!(
            path.as_str(),
            "serde_core::ser::Serialize" | "serde_core::de::Deserialize"
        ) {
            if let Ok(owner) = self.path(&imp["for"]["resolved_path"]["id"]) {
                match path.as_str() {
                    "serde_core::ser::Serialize" => graph.serializers.insert(owner.clone()),
                    _ => graph.deserializers.insert(owner.clone()),
                };
                if !array(&item["attrs"])?
                    .iter()
                    .any(|v| v == "automatically_derived")
                {
                    graph.handwritten.insert(owner);
                } else if path == "serde_core::ser::Serialize" {
                    graph.derived_writers.insert(owner);
                }
            }
            return Ok(());
        }
        if !matches!(
            path.as_str(),
            "nook_app_common::versioned::VersionFamily"
                | "nook_app_common::versioned::Versioned"
                | "nook_app_common::versioned::nested::ReadNested"
        ) {
            return Ok(());
        }
        let owner = self.path(&imp["for"]["resolved_path"]["id"])?;
        if !array(&imp["generics"]["params"])?.is_empty() {
            return Err(err(format!(
                "generic implementation needs a concrete descriptor: {owner}"
            )));
        }
        let members = array(&imp["items"])?
            .iter()
            .map(|id| self.index(id))
            .collect::<Result<Vec<_>>>()?;
        let member = |name: &str| {
            members
                .iter()
                .find(|item| item["name"] == name)
                .copied()
                .ok_or_else(|| err(format!("missing {name} on {owner}")))
        };
        match path.as_str() {
            "nook_app_common::versioned::nested::ReadNested" => {
                member("CURRENT_VARIANT")?;
                let variants = match members.iter().find(|entry| entry["name"] == "read_older") {
                    Some(method) => {
                        let implementation: super::source_span::SourceSpan =
                            serde_json::from_value(item["span"].clone())?;
                        let span = serde_json::from_value(method["span"].clone())?;
                        implementation.historical((self.1, span))?
                    }
                    None => BTreeSet::new(),
                };
                graph.nested_readers.insert(owner, variants);
            }
            "nook_app_common::versioned::VersionFamily" => {
                member("curr")?;
                if members.iter().any(|item| item["name"] == "CURRENT") {
                    return Err(err(format!(
                        "{owner} must derive CURRENT from its Current payload"
                    )));
                }
                let id =
                    Family::identity(string(&member("ID")?["inner"]["assoc_const"]["value"])?)?;
                let selected = &member("Current")?["inner"]["assoc_type"]["type"]["resolved_path"];
                if !selected["args"].is_null() {
                    return Err(err(format!("expected a concrete Current on {owner}")));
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
                    return Err(err(format!("duplicate family {owner}")));
                }
            }
            _ => {
                let family = self.path(
                    &member("Family")?["inner"]["assoc_type"]["type"]["resolved_path"]["id"],
                )?;
                let version = self.version((item, member("VERSION")?))?;
                let declaration = Declaration { family, version };
                if graph.versions.insert(owner.clone(), declaration).is_some() {
                    return Err(err(format!(
                        "duplicate Versioned implementation for {owner}"
                    )));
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
            return Err(err("VERSION must use nook_app_common::ObjectVersion"));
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
        return Err(err("expected format 61 rustdoc JSON with private items"));
    }
    let doc = Doc(value, workspace);
    for item in value["index"]
        .as_object()
        .ok_or_else(|| err("missing rustdoc index"))?
        .values()
    {
        if item["crate_id"] != 0 {
            continue;
        }
        if item["inner"].get("impl").is_some() {
            doc.read_impl(graph, item)?;
            continue;
        }
        for kind in ["enum", "struct", "type_alias"] {
            if item["inner"].get(kind).is_none() {
                continue;
            }
            let Ok(path) = doc.path(&item["id"]) else {
                continue;
            };
            if graph
                .shapes
                .insert(path.clone(), doc.shape(item, kind))
                .is_some()
            {
                return Err(err(format!("ambiguous Rust type path {path}")));
            }
        }
    }
    Ok(())
}

pub(super) fn array(value: &Value) -> Result<&Vec<Value>> {
    value
        .as_array()
        .ok_or_else(|| err("expected compiler list"))
}
pub(super) fn string(value: &Value) -> Result<&str> {
    value
        .as_str()
        .ok_or_else(|| err("expected compiler string"))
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
        assert!(doc.shape(&en, "enum").is_err());
    }
}
