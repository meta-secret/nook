//! A nested wire slot records the child's durable identity. Its variant list
//! belongs to the child and is never expanded into the parent's descriptor.
use nook_app_common::ObjectId;
use serde_json::{Value, json};

use super::document::{Declaration, Family, Graph, ShapeKind, array};
use super::{DiscoveryError, Result};

impl Graph {
    // The released V1 roots retained their original unwrapped payloads.
    pub(super) fn outer_tag(&self, payload: &Declaration) -> Result<Option<Value>> {
        let name = &payload.family;
        let tag = format!("V{}", payload.version);
        match self.family(name)?.id {
            ObjectId::IdentityEvent
            | ObjectId::StoredVaultYaml
            | ObjectId::LocalIdentityKeyring
                if payload.version.get() != 1 =>
            {
                self.tagged_family(name)?;
                return Ok(Some(json!({"tag":"version","content":"data","value":tag})));
            }
            ObjectId::GitHubCheckpoint => {}
            _ => return Ok(None),
        }
        // GitHub cursors already used an internally tagged string discriminator.
        let family = self.shape(name)?;
        let variant = array(&family.definition["variants"])?
            .iter()
            .find(|entry| entry["name"] == tag)
            .ok_or(DiscoveryError::MissingCheckpoint)?;
        if family.definition["attrs"] != json!([r#"#[serde(tag = "version")]"#])
            || !array(&variant["attrs"])?.is_empty()
            || !array(&variant["body"]["fields"][0]["attrs"])?.is_empty()
            || !self.serializers.contains(name)
            || !self.deserializers.contains(name)
            || self.handwritten.contains(name)
        {
            return Err(DiscoveryError::CheckpointDiscriminator);
        }
        Ok(Some(json!({"tag":"version","value":tag})))
    }

    pub(super) fn tagged_family(&self, name: &str) -> Result<&Family> {
        let family = self.family(name)?;
        let shape = self.shape(name)?;
        let contract = r#"#[serde(tag = "version", content = "data", deny_unknown_fields)]"#;
        if shape.kind != ShapeKind::Enum
            || shape.definition["attrs"] != json!([contract])
            || !self.serializers.contains(name)
            || !self.deserializers.contains(name)
            || self.handwritten.contains(name)
        {
            return Err(DiscoveryError::FamilyCodec {
                name: name.to_string(),
                contract,
            });
        }
        // Hooks could bypass the registered payload's reader or writer.
        for variant in array(&shape.definition["variants"])? {
            if !array(&variant["attrs"])?.is_empty()
                || !array(&variant["body"]["fields"][0]["attrs"])?.is_empty()
            {
                return Err(DiscoveryError::NestedCodec {
                    name: name.to_string(),
                });
            }
        }
        Ok(family)
    }
}
