//! A nested wire slot records the child's durable identity. Its variant list
//! belongs to the child and is never expanded into the parent's descriptor.
use serde_json::{Value, json};

use super::document::{Declaration, Family, Graph, array};
use super::{Result, err};

impl Graph {
    // GitHub cursors already used this internally tagged string discriminator.
    // Bind only the selected variant so the V1 descriptor survives future variants.
    pub(super) fn outer_tag(&self, payload: &Declaration) -> Result<Option<Value>> {
        let name = &payload.family;
        if name
            != "nook_wasm::storage::github_events::discovery::checkpoint::GitHubCheckpointVersions"
        {
            return Ok(None);
        }
        let family = self.shape(name)?;
        let tag = format!("V{}", payload.version);
        let variant = array(&family.definition["variants"])?
            .iter()
            .find(|entry| entry["name"] == tag)
            .ok_or_else(|| err("missing GitHub checkpoint variant"))?;
        if family.definition["attrs"] != json!([r#"#[serde(tag = "version")]"#])
            || !array(&variant["attrs"])?.is_empty()
            || !array(&variant["body"]["fields"][0]["attrs"])?.is_empty()
            || !self.serializers.contains(name)
            || !self.deserializers.contains(name)
            || self.handwritten.contains(name)
        {
            return Err(err("unexpected GitHub checkpoint discriminator"));
        }
        Ok(Some(json!({"tag":"version","value":tag})))
    }

    pub(super) fn nested_family(&self, name: &str) -> Result<&Family> {
        let family = self.family(name)?;
        let shape = self.shape(name)?;
        let readers = self
            .nested_readers
            .get(name)
            .ok_or_else(|| err(format!("nested family {name} requires ReadNested")))?;
        let variants = array(&shape.definition["variants"])?;
        let (_, historical) = variants
            .split_last()
            .ok_or_else(|| err("empty nested family"))?;
        if historical.len() != readers.len()
            || !historical.iter().all(|variant| {
                variant["name"]
                    .as_str()
                    .is_some_and(|tag| readers.contains(tag))
            })
        {
            return Err(err(format!(
                "nested family {name} requires read_older to cover each historical variant exactly once"
            )));
        }
        if shape.kind != "enum"
            || shape.definition["attrs"] != json!(["#[serde(untagged)]"])
            || !self.serializers.contains(name)
            || self.handwritten.contains(name)
        {
            return Err(err(format!(
                "nested family {name} requires derived untagged serialization"
            )));
        }
        // A variant hook could bypass the registered payload's writer.
        for variant in variants {
            if !array(&variant["attrs"])?.is_empty()
                || !array(&variant["body"]["fields"][0]["attrs"])?.is_empty()
            {
                return Err(err(format!("unexpected nested codec on {name}")));
            }
        }
        Ok(family)
    }

    // These are private, read-only alternatives for the exact unmerged
    // 2.0.0 identity envelope. No writer can emit the draft form. Keep
    // every field in the descriptor and traverse all payload dependencies.
    pub(super) fn identity_adapter(&self, path: &str) -> Result<bool> {
        if path == "nook_event_log::identity_control::provenance::RpState" {
            let shape = self.shape(path)?;
            let variants: Vec<Value> = ["Unrecorded", "Observed"]
                .into_iter()
                .map(|name| {
                    json!({"name":name,"attrs":[],"discriminant":null,
                       "body":{"style":"unit","fields":[]}})
                })
                .collect();
            if !array(&shape.definition["attrs"])?.is_empty()
                || shape.definition["variants"] != Value::Array(variants)
                || !self.deserializers.contains(path)
                || self.serializers.contains(path)
                || self.handwritten.contains(path)
            {
                return Err(err("unexpected observation reader"));
            }
            return Ok(true);
        }
        let variants = match path {
            "nook_event_log::identity_control::wire::storage::VersionInput" => [
                (
                    "Integer",
                    json!({"path":super::document::OBJECT_VERSION,"args":null}),
                ),
                ("Draft", json!({"path":"semver::Version","args":null})),
            ],
            "nook_event_log::identity_control::wire::storage::ProvenanceInput" => [
                (
                    "Nested",
                    json!({"nested":"nook_event_log::identity_control::provenance::IdentityProvenanceVersions"}),
                ),
                (
                    "Draft",
                    json!({"path":"nook_event_log::identity_control::provenance::IdentityProvenanceV1","args":null}),
                ),
            ],
            _ => return Ok(false),
        };
        let expected: Vec<Value> = variants
            .into_iter()
            .map(|(name, ty)| {
                json!({
                    "name":name, "attrs":[], "discriminant":null,
                    "body":{"style":"tuple","fields":[{"name":"0","attrs":[],"ty":ty}]}
                })
            })
            .collect();
        let shape = self.shape(path)?;
        if shape.definition["attrs"] != json!(["#[serde(untagged)]"])
            || shape.definition["variants"] != Value::Array(expected)
            || !self.deserializers.contains(path)
            || self.serializers.contains(path)
            || self.handwritten.contains(path)
        {
            return Err(err(format!("unexpected identity input adapter {path}")));
        }
        Ok(true)
    }
}
