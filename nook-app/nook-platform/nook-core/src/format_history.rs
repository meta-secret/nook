//! Validate the complete, authored format history before projecting recent release notes.
use semver::Version;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatChange {
    version: String,
    summary: String,
    enum_changes: Vec<FormatEnumChange>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(
    tag = "operation",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum FormatEnumChange {
    Observed {
        enum_type: String,
        variants: Vec<String>,
        behavior: String,
    },
    Added(FormatEnumTransition),
    Changed(FormatEnumTransition),
    Removed(FormatEnumTransition),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FormatEnumTransition {
    enum_type: String,
    variants: Vec<String>,
    before: String,
    after: String,
}

impl FormatEnumChange {
    fn valid(&self) -> bool {
        let (name, variants, described) = match self {
            Self::Observed {
                enum_type,
                variants,
                behavior,
            } => (enum_type, variants, !behavior.trim().is_empty()),
            Self::Added(change) | Self::Changed(change) | Self::Removed(change) => (
                &change.enum_type,
                &change.variants,
                !change.before.trim().is_empty()
                    && !change.after.trim().is_empty()
                    && change.before != change.after,
            ),
        };
        described
            && !name.trim().is_empty()
            && !variants.is_empty()
            && variants.iter().all(|v| !v.trim().is_empty())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FormatHistoryError {
    #[error("Invalid format history JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Invalid format history semantic version: {0}")]
    Version(#[from] semver::Error),
    #[error("Format history must be nonempty and strictly newest first by semantic version")]
    Order,
    #[error("Format history {0} needs a summary and complete enum details")]
    Description(String),
    #[error("Format history does not match the declared semantic version {0}")]
    Current(Version),
}

pub struct FormatHistory(Vec<FormatChange>);

impl FormatHistory {
    const RECENT: usize = 3;

    pub fn read(source: &str) -> Result<Self, FormatHistoryError> {
        let entries: Vec<FormatChange> = serde_json::from_str(source)?;
        if entries.is_empty() {
            return Err(FormatHistoryError::Order);
        }
        let mut previous: Option<Version> = None;
        for entry in &entries {
            let version = Version::parse(&entry.version)?;
            if previous
                .as_ref()
                .is_some_and(|p| !p.cmp_precedence(&version).is_gt())
            {
                return Err(FormatHistoryError::Order);
            }
            if entry.summary.trim().is_empty()
                || !entry.enum_changes.iter().all(FormatEnumChange::valid)
            {
                return Err(FormatHistoryError::Description(entry.version.clone()));
            }
            previous = Some(version);
        }
        Ok(Self(entries))
    }

    /// All recorded changes in the tracked source. Truncation applies only to release output.
    #[must_use]
    pub fn entries(&self) -> &[FormatChange] {
        &self.0
    }

    /// Writers with one declared current format must match the head of their history.
    pub fn recent_current(
        &self,
        version: &Version,
    ) -> Result<Vec<FormatChange>, FormatHistoryError> {
        if self
            .0
            .first()
            .is_none_or(|head| head.version != version.to_string())
        {
            return Err(FormatHistoryError::Current(version.clone()));
        }
        self.recent_at(version)
    }

    /// A compiled layout can target an older entry of the same browser schema history.
    pub fn recent_at(&self, version: &Version) -> Result<Vec<FormatChange>, FormatHistoryError> {
        let version_text = version.to_string();
        let mut entries = self
            .0
            .iter()
            .skip_while(|entry| entry.version != version_text)
            .peekable();
        if entries.peek().is_none() {
            return Err(FormatHistoryError::Current(version.clone()));
        }
        Ok(entries.take(Self::RECENT).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn note(version: &str) -> Value {
        json!({"version":version, "summary":"Documents an event operation.", "enumChanges":[
            {"operation":"changed","enumType":"VaultOperation","variants":["EpochCheckpoint"],"before":"Retain","after":"Replace"}
        ]})
    }

    #[test]
    fn older_records_remain_in_full_history_but_only_three_reach_a_report() -> anyhow::Result<()> {
        let source = ["3.1.0", "3.0.1", "3.0.0", "2.0.0"].map(note);
        let history = FormatHistory::read(&serde_json::to_string(&source)?)?;
        assert_eq!(history.entries().len(), 4);
        let current = Version::new(3, 1, 0);
        assert_eq!(
            serde_json::to_value(history.recent_current(&current)?)?,
            serde_json::to_value(source.iter().take(3).collect::<Vec<_>>())?
        );
        let prior = Version::new(3, 0, 0);
        assert!(history.recent_current(&prior).is_err());
        assert_eq!(
            serde_json::to_value(history.recent_at(&prior)?)?,
            serde_json::to_value(source.iter().skip(2).collect::<Vec<_>>())?
        );
        Ok(())
    }

    #[test]
    fn invalid_semver_order_and_incomplete_enum_transitions_fail_even_beyond_the_display_window()
    -> anyhow::Result<()> {
        for versions in [
            vec![],
            vec!["2.0"],
            vec!["1.0.0", "2.0.0"],
            vec!["1.0.0", "1.0.0"],
            vec!["1.0.0+a", "1.0.0+b"],
        ] {
            let entries: Vec<_> = versions.into_iter().map(note).collect();
            assert!(FormatHistory::read(&serde_json::to_string(&entries)?).is_err());
        }
        for invalid in [
            json!({"version":"1.0.0","summary":" ","enumChanges":[]}),
            json!({"version":"1.0.0","summary":"changed","enumChanges":[{"operation":"changed","enumType":"VaultOperation","variants":["EpochCheckpoint"],"before":"retained"}]}),
            json!({"version":"1.0.0","summary":"changed","enumChanges":[{"operation":"observed","enumType":"VaultOperation","variants":[],"behavior":"retained"}]}),
        ] {
            let entries = [note("4.0.0"), note("3.0.0"), note("2.0.0"), invalid];
            assert!(FormatHistory::read(&serde_json::to_string(&entries)?).is_err());
        }
        Ok(())
    }
}
