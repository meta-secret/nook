use std::collections::{BTreeMap, BTreeSet};

use nook_app_common::{ObjectId, ObjectVersion};
use serde_json::{Value, json};

use super::{Result, err};

pub(super) struct Shape {
    pub kind: String,
    pub definition: Value,
    pub links: BTreeSet<String>,
}

pub(super) struct Declaration {
    pub id: ObjectId,
    pub version: ObjectVersion,
}

impl Declaration {
    // Rustdoc preserves named paths but may redact expressions such as constructor calls.
    // Require the exact enum paths in the owning impl, independent of the linked list.
    fn from_members(members: &[&Value]) -> Result<Self> {
        let value = |name: &str| {
            members
                .iter()
                .find(|member| member["name"] == name)
                .and_then(|member| member["inner"]["assoc_const"]["value"].as_str())
                .ok_or_else(|| err(format!("missing Versioned::{name} declaration")))
        };
        let id = value("ID")?;
        let version = value("VERSION")?;
        let id = id
            .strip_prefix("ObjectId::")
            .and_then(|variant| variant.parse().ok())
            .ok_or_else(|| err(format!("expected a known ObjectId variant, got {id}")))?;
        let version = version
            .strip_prefix("ObjectVersion::")
            .and_then(|variant| variant.parse().ok())
            .ok_or_else(|| {
                err(format!(
                    "expected a known ObjectVersion variant, got {version}"
                ))
            })?;
        Ok(Self { id, version })
    }
}

#[derive(Default)]
pub(super) struct Graph {
    pub shapes: BTreeMap<String, Result<Shape>>,
    pub versions: BTreeMap<String, Declaration>,
    current: BTreeMap<String, String>,
    pub handwritten: BTreeSet<String>,
    pub conversions: super::conversions::Conversions,
}

impl Graph {
    pub(super) fn current_payload(&self, family: &str) -> Result<&str> {
        self.current
            .get(family)
            .map(String::as_str)
            .ok_or_else(|| err(format!("missing current payload for {family}")))
    }

    pub(super) fn check_families(&self) -> Result<()> {
        for (family, payload) in &self.current {
            let declaration = self.versions.get(payload).ok_or_else(|| {
                err(format!("unregistered current payload {payload} in {family}"))
            })?;
            let suffix = match declaration.version {
                ObjectVersion::V1_0_0 => "V1",
                ObjectVersion::V2_0_0 => "V2",
            };
            match payload.strip_suffix(suffix) {
                Some(name) if name == family => {}
                _ => return Err(err(format!("wrong current payload {payload} for {family}"))),
            }
        }
        let active: BTreeSet<_> = self.current.values().collect();
        if let Some(path) = self.versions.keys().find(|path| !active.contains(path)) {
            return Err(err(format!("no version family selects {path} as current")));
        }
        Ok(())
    }

    // The original V1 archive predates the explicit payload suffix. Keep its
    // qualified family name only when the compiler links FooVersions::Current
    // to this exact FooV1 and its independent version is still 1.0.0.
    pub(super) fn archive_path<'a>(&self, path: &'a str) -> &'a str {
        match path.strip_suffix("V1") {
            Some(name) if self.current.get(name).is_some_and(|owner| owner == path) => name,
            _ => path,
        }
    }

    // A Rustdoc field type can contain paths inside generic arguments.
    // Leave field names, Serde attributes, variants and codec samples alone.
    pub(super) fn archive_references(&self, ty: &mut Value) {
        match ty {
            Value::Object(fields) => {
                if let Some(Value::String(path)) = fields.get_mut("path") {
                    *path = self.archive_path(path).to_owned();
                }
                for child in fields.values_mut() {
                    self.archive_references(child);
                }
            }
            Value::Array(children) => {
                for child in children {
                    self.archive_references(child);
                }
            }
            _ => {}
        }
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
            if let Ok(owner) = self.path(&imp["for"]["resolved_path"]["id"])
                && !array(&item["attrs"])?
                    .iter()
                    .any(|v| v == "automatically_derived")
            {
                graph.handwritten.insert(owner);
            }
            return Ok(());
        }
        if let "nook_app_common::versioned::VersionFamily" = path.as_str() {
            let family = self.path(&imp["for"]["resolved_path"]["id"])?;
            let payload = self.current_payload(imp)?;
            let name = family
                .rsplit("::")
                .next()
                .and_then(|s| s.strip_suffix("Versions"))
                .ok_or_else(|| err(format!("expected a named version family at {family}")))?;
            let (module, _) = payload
                .rsplit_once("::")
                .ok_or_else(|| err(format!("missing payload module for {family}")))?;
            if let Some(other) = graph.current.insert(format!("{module}::{name}"), payload) {
                return Err(err(format!("duplicate family {family} for {other}")));
            }
            return Ok(());
        }
        if path != "nook_app_common::versioned::Versioned" {
            return Ok(());
        }
        let owner = self.path(&imp["for"]["resolved_path"]["id"])?;
        if !array(&imp["generics"]["params"])?.is_empty() {
            return Err(err(format!(
                "generic Versioned implementation needs a concrete descriptor: {owner}"
            )));
        }
        let members = array(&imp["items"])?
            .iter()
            .map(|id| self.index(id))
            .collect::<Result<Vec<_>>>()?;
        let declaration = Declaration::from_members(&members)
            .map_err(|error| err(format!("{owner}: {error}")))?;
        match graph.versions.insert(owner.clone(), declaration) {
            None => Ok(()),
            Some(_) => Err(err(format!(
                "duplicate Versioned implementation for {owner}"
            ))),
        }
    }

    fn current_payload(&self, implementation: &Value) -> Result<String> {
        for member in array(&implementation["items"])? {
            let item = self.index(member)?;
            if let Some("Current") = item["name"].as_str() {
                return self.path(&item["inner"]["assoc_type"]["type"]["resolved_path"]["id"]);
            }
        }
        Err(err("missing VersionFamily::Current"))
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
    fn only_the_selected_v1_payload_uses_the_original_archive_path() -> Result<()> {
        let family = "models::Event";
        let v1 = "models::EventV1";
        let v2 = "models::EventV2";
        let mut graph = Graph::default();
        graph.versions.insert(
            v1.into(),
            Declaration {
                id: ObjectId::VaultEvent,
                version: ObjectVersion::V1_0_0,
            },
        );
        assert!(graph.check_families().is_err());
        graph.current.insert(family.into(), v1.into());
        graph.check_families()?;
        assert_eq!(graph.archive_path(v1), family);
        assert_eq!(graph.archive_path("models::RenamedV1"), "models::RenamedV1");
        assert_eq!(graph.archive_path("other::EventV1"), "other::EventV1");

        graph.current.insert(family.into(), v2.into());
        assert!(graph.check_families().is_err());
        graph.versions.insert(
            v2.into(),
            Declaration {
                id: ObjectId::VaultEvent,
                version: ObjectVersion::V2_0_0,
            },
        );
        assert!(graph.check_families().is_err());
        assert!(graph.versions.remove(v1).is_some());
        graph.check_families()?;
        assert_eq!(graph.current_payload(family)?, v2);
        assert_eq!(graph.archive_path(v2), v2);
        assert_eq!(graph.archive_path(v1), v1);
    }

    #[test]
    fn a_family_cannot_silently_rename_or_relabel_its_current_payload() -> Result<()> {
        let mut graph = Graph::default();
        graph
            .current
            .insert("models::Event".into(), "models::RenamedV1".into());
        graph.versions.insert(
            "models::RenamedV1".into(),
            Declaration {
                id: ObjectId::IdentityEvent,
                version: ObjectVersion::V1_0_0,
            },
        );
        assert!(graph.check_families().is_err());
        graph.current.clear();
        graph
            .current
            .insert("models::Renamed".into(), "models::RenamedV1".into());
        graph.check_families()?;
        let declaration = graph
            .versions
            .get_mut("models::RenamedV1")
            .ok_or_else(|| err("missing payload declaration"))?;
        declaration.version = ObjectVersion::V2_0_0;
        assert!(graph.check_families().is_err());
        Ok(())
    }

    #[test]
    fn undeclared_objects_and_versions_cannot_enter_the_inventory() {
        let mut id = json!({"name":"ID","inner":{"assoc_const":{"value":"ObjectId::VaultEvent"}}});
        let mut version =
            json!({"name":"VERSION","inner":{"assoc_const":{"value":"ObjectVersion::V1_0_0"}}});
        for value in [
            "ObjectId::FutureObject",
            "Other::VaultEvent",
            r#""vault-event""#,
        ] {
            id["inner"]["assoc_const"]["value"] = value.into();
            assert!(Declaration::from_members(&[&id, &version]).is_err());
        }
        id["inner"]["assoc_const"]["value"] = "ObjectId::VaultEvent".into();
        for value in ["ObjectVersion::V9_9_9", r#""1.0.0""#, "_"] {
            version["inner"]["assoc_const"]["value"] = value.into();
            assert!(Declaration::from_members(&[&id, &version]).is_err());
        }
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
