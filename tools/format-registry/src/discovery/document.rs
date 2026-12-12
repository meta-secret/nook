use std::collections::{BTreeMap, BTreeSet};

use nook_app_common::ObjectId;
use serde_json::{Value, json};

use super::{Result, err};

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
    pub version: u32,
}

pub(super) struct Family {
    pub id: ObjectId,
    pub history: Vec<String>,
}

impl Family {
    pub(super) fn latest(&self) -> Result<&str> {
        self.history
            .last()
            .map(String::as_str)
            .ok_or_else(|| err("empty typed history"))
    }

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
    pub handwritten: BTreeSet<String>,
    pub derived_writers: BTreeSet<String>,
    pub serializers: BTreeSet<String>,
    pub deserializers: BTreeSet<String>,
    pub conversions: super::conversions::Conversions,
}

impl Graph {
    pub(super) fn family(&self, path: &str) -> Result<&Family> {
        self.families
            .get(path)
            .ok_or_else(|| err(format!("missing family {path}")))
    }

    // Each enum must own exactly the revisions in its typed history, including
    // historical readers. Only the final payload is callable as a live descriptor.
    pub(super) fn check_families(&self) -> Result<BTreeMap<String, &str>> {
        let mut current = BTreeMap::new();
        let mut owned = BTreeSet::new();
        let mut ids = BTreeSet::new();
        for (name, family) in &self.families {
            if !ids.insert(family.id) {
                return Err(err(format!("duplicate family ID {}", family.id.wire_id())));
            }
            let stem = name
                .rsplit("::")
                .next()
                .and_then(|s| s.strip_suffix("Versions"))
                .ok_or_else(|| err(format!("expected a named version family at {name}")))?;
            let shape = self.shape(name)?;
            let mut variants = BTreeMap::new();
            for variant in array(&shape.definition["variants"])? {
                let body = &variant["body"];
                let [field] = array(&body["fields"])?.as_slice() else {
                    return Err(err(format!("expected one payload per variant of {name}")));
                };
                let payload = string(&field["ty"]["path"])?;
                if body["style"] != "tuple"
                    || !field["ty"]["args"].is_null()
                    || variants
                        .insert(payload, string(&variant["name"])?)
                        .is_some()
                {
                    return Err(err(format!("invalid or duplicate {payload} in {name}")));
                }
            }
            let mut previous = None;
            for payload in &family.history {
                let declaration = self
                    .versions
                    .get(payload)
                    .ok_or_else(|| err(format!("unregistered payload {payload} in {name}")))?;
                let version = declaration.version;
                let suffix = format!("V{version}");
                let leaf = payload.rsplit("::").next();
                if declaration.family != *name
                    || !owned.insert(payload)
                    || previous.is_some_and(|prior| prior >= version)
                    || variants.remove(payload.as_str()) != Some(suffix.as_str())
                    || leaf != Some(format!("{stem}{suffix}").as_str())
                {
                    return Err(err(format!(
                        "invalid revision {version} for {payload} in {name}"
                    )));
                }
                previous = Some(version);
            }
            if let Some((extra, _)) = variants.first_key_value() {
                return Err(err(format!(
                    "{extra} missing from the typed history of {name}"
                )));
            }
            let latest = family.latest()?;
            let (module, _) = latest
                .rsplit_once("::")
                .ok_or_else(|| err(format!("missing module for {latest}")))?;
            if let Some(other) = current.insert(format!("{module}::{stem}"), latest) {
                return Err(err(format!("duplicate family {name} for {other}")));
            }
        }
        if let Some(path) = self.versions.keys().find(|path| !owned.contains(path)) {
            return Err(err(format!("no family owns {path}")));
        }
        Ok(current)
    }

    // The original 1.0.0 archive predates the explicit suffix. Restore only
    // the qualified name of a checked family member at that exact revision.
    pub(super) fn archive_path<'a>(&self, path: &'a str) -> &'a str {
        match self.versions.get(path) {
            Some(payload) if payload.version == 1 => path.strip_suffix("V1").unwrap_or(path),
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

struct Doc<'a>(&'a Value);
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
            "nook_app_common::versioned::VersionFamily" | "nook_app_common::versioned::Versioned"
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
                .map(|item| &item["inner"])
                .ok_or_else(|| err(format!("missing {name} on {owner}")))
        };
        match path.as_str() {
            "nook_app_common::versioned::VersionFamily" => {
                let id = Family::identity(string(&member("ID")?["assoc_const"]["value"])?)?;
                let history = self.history(&member("History")?["assoc_type"]["type"])?;
                if graph
                    .families
                    .insert(owner.clone(), Family { id, history })
                    .is_some()
                {
                    return Err(err(format!("duplicate family {owner}")));
                }
            }
            _ => {
                let family =
                    self.path(&member("Family")?["assoc_type"]["type"]["resolved_path"]["id"])?;
                let version = Declaration::version(&member("VERSION")?["assoc_const"])?;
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

    fn history(&self, ty: &Value) -> Result<Vec<String>> {
        let reference = &ty["resolved_path"];
        let path = self.path(&reference["id"])?;
        let args = array(&reference["args"]["angle_bracketed"]["args"])?;
        let (mut history, payload) = match (path.as_str(), args.as_slice()) {
            ("nook_app_common::versioned::Initial", [first]) => (Vec::new(), first),
            ("nook_app_common::versioned::Next", [prior, next]) => {
                (self.history(&prior["type"])?, next)
            }
            _ => {
                return Err(err(format!(
                    "expected Initial or Next in typed history, got {path}"
                )));
            }
        };
        history.push(self.path(&payload["type"]["resolved_path"]["id"])?);
        Ok(history)
    }
}

impl Declaration {
    fn version(constant: &Value) -> Result<u32> {
        let literal = string(&constant["value"])?;
        match literal.parse::<u32>() {
            Ok(number) if number > 0 && constant["type"]["primitive"] == "u32" => Ok(number),
            _ => Err(err(format!(
                "expected a positive u32 VERSION literal, got {literal}"
            ))),
        }
    }
}

pub(super) fn add_document(graph: &mut Graph, value: &Value) -> Result<()> {
    if value["format_version"] != 61 || value["includes_private"] != true {
        return Err(err("expected format 61 rustdoc JSON with private items"));
    }
    let doc = Doc(value);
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
    fn a_concrete_positive_integer_and_known_family_id_are_required() -> Result<()> {
        let mut item = json!({"type":{"primitive":"u32"},"value":"12"});
        assert_eq!(Declaration::version(&item)?, 12);
        item["type"]["primitive"] = "u64".into();
        assert!(Declaration::version(&item).is_err());
        item["type"]["primitive"] = "u32".into();
        for value in ["0", "_", "VERSION", "1.0.0", "4294967296", "-1"] {
            item["value"] = value.into();
            assert!(Declaration::version(&item).is_err());
        }
        for value in ["ObjectId::Unknown", "Other::VaultEvent", "vault-event"] {
            assert!(Family::identity(value).is_err());
        }
        Ok(())
    }

    #[test]
    fn incomplete_or_unknown_compiler_facts_block_inventory() {
        let raw = json!({"format_version":61,"includes_private":false});
        assert!(add_document(&mut Graph::default(), &raw).is_err());
        let doc = Doc(&raw);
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
