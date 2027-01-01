//! Optional wire labels retain explicit unnamed membership in the domain.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum MemberLabelState {
    Named(String),
    #[default]
    Unnamed,
}

impl MemberLabelState {
    pub fn is_unnamed(&self) -> bool {
        matches!(self, Self::Unnamed)
    }
}

/// The browser exposes an unnamed roster entry as an empty display label.
impl From<MemberLabelState> for crate::MemberLabel {
    fn from(label: MemberLabelState) -> Self {
        match label {
            MemberLabelState::Named(label) => Self::from(label),
            MemberLabelState::Unnamed => Self::from(String::new()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multi_device_api::{AppKey, MemberEntry};
    use crate::{DeviceSigningPublicKey, KeyringMember};

    #[test]
    fn only_an_empty_event_label_is_unnamed() {
        use crate::MemberLabel;
        assert_eq!(
            MemberLabelState::from(MemberLabel::from(String::new())),
            MemberLabelState::Unnamed
        );
        assert_eq!(
            MemberLabelState::from(MemberLabel::from(" ".to_owned())),
            MemberLabelState::Named(" ".to_owned())
        );
    }

    #[test]
    fn named_label_roundtrips_as_a_wire_string() -> anyhow::Result<()> {
        let app = AppKey::generate()?;
        let label = MemberLabelState::Named("Laptop".to_owned());
        let encoded = serde_json::to_string(&label)?;
        assert_eq!(encoded, "\"Laptop\"");
        assert_eq!(serde_json::from_str::<MemberLabelState>(&encoded)?, label);

        let keyring_member = KeyringMember {
            app_id: app.app_id().clone(),
            auth_id: app.auth_id(),
            public_key: app.public_key(),
            signing_public_key: DeviceSigningPublicKey::Unavailable,
            label: label.clone(),
        };
        let encoded_keyring_member = serde_json::to_string(&keyring_member)?;
        assert!(encoded_keyring_member.contains("\"label\":\"Laptop\""));
        assert_eq!(
            serde_json::from_str::<KeyringMember>(&encoded_keyring_member)?,
            keyring_member
        );

        let roster_member = MemberEntry {
            pk_id: app.auth_id(),
            pk: app.public_key(),
            label: label.clone(),
            enrolled_at: String::new(),
        };
        let encoded_roster_member = serde_json::to_string(&roster_member)?;
        assert!(encoded_roster_member.contains("\"label\":\"Laptop\""));
        assert_eq!(
            serde_json::from_str::<MemberEntry>(&encoded_roster_member)?,
            roster_member
        );
        assert!(!label.is_unnamed());
        assert_eq!(
            crate::MemberLabel::from(label),
            crate::MemberLabel::from("Laptop".to_owned())
        );
        Ok(())
    }

    #[test]
    fn unnamed_label_roundtrips_as_wire_null() -> anyhow::Result<()> {
        let app = AppKey::generate()?;
        let label = MemberLabelState::default();
        let encoded = serde_json::to_string(&label)?;
        assert_eq!(encoded, "null");
        assert_eq!(serde_json::from_str::<MemberLabelState>(&encoded)?, label);

        let keyring_member = KeyringMember {
            app_id: app.app_id().clone(),
            auth_id: app.auth_id(),
            public_key: app.public_key(),
            signing_public_key: DeviceSigningPublicKey::Unavailable,
            label: label.clone(),
        };
        let mut keyring_wire = serde_json::to_value(&keyring_member)?;
        assert!(keyring_wire.get("label").is_none());
        let serde_json::Value::Object(keyring_fields) = &mut keyring_wire else {
            return Err(anyhow::anyhow!("keyring member wire must be an object"));
        };
        keyring_fields.insert("label".to_owned(), serde_json::Value::Null);
        assert_eq!(
            serde_json::from_value::<KeyringMember>(keyring_wire)?.label,
            MemberLabelState::Unnamed
        );

        let roster_member = MemberEntry {
            pk_id: app.auth_id(),
            pk: app.public_key(),
            label: label.clone(),
            enrolled_at: String::new(),
        };
        let mut roster_wire = serde_json::to_value(&roster_member)?;
        assert!(roster_wire.get("label").is_none());
        let serde_json::Value::Object(roster_fields) = &mut roster_wire else {
            return Err(anyhow::anyhow!("roster member wire must be an object"));
        };
        roster_fields.insert("label".to_owned(), serde_json::Value::Null);
        assert_eq!(
            serde_json::from_value::<MemberEntry>(roster_wire)?.label,
            MemberLabelState::Unnamed
        );
        assert!(label.is_unnamed());
        assert_eq!(
            crate::MemberLabel::from(label),
            crate::MemberLabel::from(String::new())
        );
        Ok(())
    }
}
