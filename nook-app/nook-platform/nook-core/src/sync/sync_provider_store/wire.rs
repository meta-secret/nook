//! Decoding of the persisted provider snapshot.
use crate::AuthProvidersSnapshot;
use serde_json::Value;

impl TryFrom<Value> for AuthProvidersSnapshot {
    type Error = serde_json::Error;

    /// Decode a stored snapshot. Nothing stored yet is an empty snapshot;
    /// anything else must be the current tagged wire shape.
    fn try_from(raw: Value) -> Result<Self, Self::Error> {
        match raw {
            Value::Null => Ok(Self::default()),
            raw => serde_json::from_value(raw),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ActiveVaultScope, StorageProvider, StoredProvider};
    use serde_json::json;

    #[test]
    fn nothing_stored_is_an_empty_snapshot() -> anyhow::Result<()> {
        assert_eq!(
            AuthProvidersSnapshot::try_from(Value::Null)?,
            AuthProvidersSnapshot::default()
        );
        Ok(())
    }

    #[test]
    fn stored_snapshots_round_trip_and_other_shapes_are_rejected() -> anyhow::Result<()> {
        let snapshot = AuthProvidersSnapshot {
            providers: vec![StorageProvider::fixture(
                "first",
                StoredProvider::github_fixture()?,
            )],
            active_vault_store_id: ActiveVaultScope::StoreId(" vault ".to_owned()),
        };
        assert_eq!(
            AuthProvidersSnapshot::try_from(serde_json::to_value(&snapshot)?)?,
            snapshot
        );
        for raw in [
            json!({"providers": [], "activeVaultStoreId": "vault-1"}),
            json!({"providers": [{"id": "x", "type": "github", "githubPat": "pat"}]}),
            json!({"providers": false}),
            json!(17),
        ] {
            assert!(AuthProvidersSnapshot::try_from(raw).is_err());
        }
        Ok(())
    }
}
