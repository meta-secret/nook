//! Shared admission of the optional wire discriminator without optional domain state.
use super::SentinelAnnouncementKind;
use crate::{MultiDeviceError, MultiDeviceResult};
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct SentinelPayloadHeader {
    #[serde(default)]
    kind: SentinelPayloadClassification,
}

#[derive(Default, Deserialize)]
#[serde(from = "SentinelAnnouncementKind")]
pub(super) enum SentinelPayloadClassification {
    PublicKeyAnnouncement,
    #[default]
    ParticipantResponseCandidate,
}

impl From<SentinelAnnouncementKind> for SentinelPayloadClassification {
    fn from(kind: SentinelAnnouncementKind) -> Self {
        match kind {
            SentinelAnnouncementKind::PublicKeyAnnouncement => Self::PublicKeyAnnouncement,
        }
    }
}

impl SentinelPayloadHeader {
    pub(super) fn parse(payload: &str) -> MultiDeviceResult<Self> {
        serde_json::from_str(payload).map_err(|_| MultiDeviceError::InvalidSentinelGenesisPayload)
    }

    pub(super) fn classification(self) -> SentinelPayloadClassification {
        self.kind
    }
}

#[cfg(test)]
mod tests {
    use super::{SentinelPayloadClassification, SentinelPayloadHeader};

    #[test]
    fn announcement_kind_is_exact_signed_text() -> anyhow::Result<()> {
        let kind = super::SentinelAnnouncementKind::PublicKeyAnnouncement;
        assert_eq!(serde_json::to_string(&kind)?, r#""publicKeyAnnouncement""#);
        for invalid in [r#""unknown""#, "0", r#"{"publicKeyAnnouncement":null}"#] {
            assert!(serde_json::from_str::<super::SentinelAnnouncementKind>(invalid).is_err());
        }
        Ok(())
    }

    #[test]
    fn only_an_absent_discriminator_can_indicate_a_participant_response() -> anyhow::Result<()> {
        assert!(matches!(
            SentinelPayloadHeader::parse(r#"{}"#)?.classification(),
            SentinelPayloadClassification::ParticipantResponseCandidate
        ));
        assert!(matches!(
            SentinelPayloadHeader::parse(r#"{"kind":"publicKeyAnnouncement"}"#)?.classification(),
            SentinelPayloadClassification::PublicKeyAnnouncement
        ));
        for payload in [
            r#"{"kind":null}"#,
            r#"{"kind":"unknown"}"#,
            r#"{"kind":true}"#,
            r#"{"kind":1}"#,
            r#"{"kind":[]}"#,
            r#"{"kind":{}}"#,
            "null",
        ] {
            assert!(SentinelPayloadHeader::parse(payload).is_err());
        }
        Ok(())
    }
}
