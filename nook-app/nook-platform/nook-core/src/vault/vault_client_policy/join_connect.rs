//! Where connect opens a vault while this browser joins a keyring: through
//! the first sync row of the join, or through the draft being set up.

use serde::{Deserialize, Serialize};
use tsify::Tsify;

use super::{JoinEnrollmentState, VaultAuthenticationState};
use crate::{StorageConnection, StorageProvider};

/// The session facts and sync rows that decide where connect reads from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct JoinConnectRequest {
    pub authentication: VaultAuthenticationState,
    #[tsify(type = "JoinEnrollmentState")]
    pub join_state: JoinConnectEnrollment,
    pub sync_providers: Vec<StorageProvider>,
}

/// The join state, carried on the wire as the existing numeric
/// `JoinEnrollmentState` the page already holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u32", into = "u32")]
pub struct JoinConnectEnrollment(pub JoinEnrollmentState);

/// Where connect reads the vault from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Tsify)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum JoinConnectSource {
    /// The draft the person is setting up.
    Draft,
    /// A join in progress connects through the first sync row.
    JoinProvider { connection: StorageConnection },
}

impl From<JoinConnectRequest> for JoinConnectSource {
    /// A session that is not signed in, joins a keyring, and has a sync
    /// row connects through the first one; anything else reads the draft.
    fn from(request: JoinConnectRequest) -> Self {
        let JoinConnectEnrollment(join_state) = request.join_state;
        match (
            request.authentication,
            join_state,
            request.sync_providers.into_iter().next(),
        ) {
            (
                VaultAuthenticationState::Unauthenticated,
                JoinEnrollmentState::NeedsRequest | JoinEnrollmentState::Pending,
                Some(first),
            ) => JoinConnectSource::JoinProvider {
                connection: StorageConnection::from(first),
            },
            (VaultAuthenticationState::Authenticated, _, _)
            | (_, JoinEnrollmentState::None, _)
            | (_, _, None) => JoinConnectSource::Draft,
        }
    }
}

impl From<JoinConnectEnrollment> for u32 {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: encodes the wasm-bindgen join state discriminant"
        )
    )]
    fn from(enrollment: JoinConnectEnrollment) -> Self {
        enrollment.0 as Self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown join enrollment state")]
pub struct UnknownJoinEnrollmentState;

impl TryFrom<u32> for JoinConnectEnrollment {
    type Error = UnknownJoinEnrollmentState;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: accepts the wasm-bindgen join state discriminant"
        )
    )]
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            state if state == JoinEnrollmentState::None as u32 => {
                Ok(Self(JoinEnrollmentState::None))
            }
            state if state == JoinEnrollmentState::NeedsRequest as u32 => {
                Ok(Self(JoinEnrollmentState::NeedsRequest))
            }
            state if state == JoinEnrollmentState::Pending as u32 => {
                Ok(Self(JoinEnrollmentState::Pending))
            }
            _ => Err(UnknownJoinEnrollmentState),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GithubProvider, StoredProvider};

    fn row(repo: &str) -> anyhow::Result<StorageProvider> {
        Ok(StorageProvider::fixture(
            &format!("github-{repo}"),
            StoredProvider::Github(GithubProvider::fixture(repo, "TEST-ONLY-github-token")?),
        ))
    }

    fn request(
        authentication: VaultAuthenticationState,
        join_state: JoinEnrollmentState,
        sync_providers: Vec<StorageProvider>,
    ) -> JoinConnectRequest {
        JoinConnectRequest {
            authentication,
            join_state: JoinConnectEnrollment(join_state),
            sync_providers,
        }
    }

    #[test]
    fn a_join_without_a_session_connects_through_the_first_sync_row() -> anyhow::Result<()> {
        let rows = vec![row("first")?, row("second")?];
        let expected = StorageConnection::from(row("first")?);
        for join_state in [
            JoinEnrollmentState::NeedsRequest,
            JoinEnrollmentState::Pending,
        ] {
            assert_eq!(
                JoinConnectSource::from(request(
                    VaultAuthenticationState::Unauthenticated,
                    join_state,
                    rows.clone()
                )),
                JoinConnectSource::JoinProvider {
                    connection: expected.clone()
                }
            );
        }
        Ok(())
    }

    #[test]
    fn a_session_no_join_or_no_row_reads_the_draft() -> anyhow::Result<()> {
        let rows = vec![row("first")?];
        assert_eq!(
            JoinConnectSource::from(request(
                VaultAuthenticationState::Authenticated,
                JoinEnrollmentState::Pending,
                rows.clone()
            )),
            JoinConnectSource::Draft
        );
        assert_eq!(
            JoinConnectSource::from(request(
                VaultAuthenticationState::Unauthenticated,
                JoinEnrollmentState::None,
                rows
            )),
            JoinConnectSource::Draft
        );
        assert_eq!(
            JoinConnectSource::from(request(
                VaultAuthenticationState::Unauthenticated,
                JoinEnrollmentState::Pending,
                Vec::new()
            )),
            JoinConnectSource::Draft
        );
        Ok(())
    }

    #[test]
    fn the_join_state_keeps_its_numeric_wire_form() -> anyhow::Result<()> {
        assert_eq!(
            JoinConnectEnrollment::try_from(u32::MAX),
            Err(UnknownJoinEnrollmentState)
        );
        let wire = serde_json::json!({
            "authentication": "unauthenticated",
            "joinState": 2,
            "syncProviders": [],
        });
        let decoded: JoinConnectRequest = serde_json::from_value(wire.clone())?;
        assert_eq!(
            decoded.join_state,
            JoinConnectEnrollment(JoinEnrollmentState::Pending)
        );
        assert_eq!(serde_json::to_value(&decoded)?, wire);
        assert!(
            serde_json::from_value::<JoinConnectRequest>(serde_json::json!({
                "authentication": "unauthenticated",
                "joinState": 7,
                "syncProviders": [],
            }))
            .is_err()
        );
        Ok(())
    }
}
