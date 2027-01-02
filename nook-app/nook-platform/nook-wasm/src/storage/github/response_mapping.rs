//! GitHub REST response decoding and status mapping.

use super::{GitHubOwner, Sha256Hex};
use crate::NookError;
use crate::storage::remote_event::RemoteEventRead;
use nook_core::{EventStorageBytes, EventStorageText};
use reqwest::StatusCode;
use serde::Deserialize;

use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{GitHubRequest as Operation, ProtocolViolation};

pub(super) struct GitHubApiResponses;

#[derive(Clone, Copy)]
pub(crate) struct GitHubStorageClientGithubUsernameResponse<'a> {
    pub(crate) status: StatusCode,
    pub(crate) text: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum RepositoryLookup {
    Exists,
    Missing,
}

pub(in crate::storage) struct GitHubContentsResponse<'a> {
    pub(in crate::storage) status: StatusCode,
    pub(in crate::storage) text: &'a str,
}

#[derive(Deserialize)]
struct GitHubFileResponse {
    content: String,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitHubUserResponse {
    login: String,
    node_id: String,
}

impl TryFrom<GitHubStorageClientGithubUsernameResponse<'_>> for GitHubOwner {
    type Error = NookError;

    fn try_from(
        request: GitHubStorageClientGithubUsernameResponse<'_>,
    ) -> Result<Self, Self::Error> {
        let GitHubStorageClientGithubUsernameResponse { status, text } = request;
        match status {
            success if success.is_success() => {}
            other => return Err(Operation::AuthenticatedUser.answered(other)),
        }

        let parsed: GitHubUserResponse = serde_json::from_str(text)
            .map_err(|error| Operation::AuthenticatedUser.response_error(error))?;

        if parsed.node_id.is_empty()
            || parsed.node_id.len() > 256
            || !parsed.node_id.bytes().all(|b| b.is_ascii_graphic())
            || parsed.login.is_empty()
            || !parsed
                .login
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(Operation::AuthenticatedUser.protocol(ProtocolViolation::InvalidAccount));
        }
        Ok(GitHubOwner {
            login: parsed.login,
            account: Sha256Hex::from_bytes(parsed.node_id.as_bytes()),
        })
    }
}

impl GitHubApiResponses {
    /// Only GitHub's creation response establishes that the requested
    /// repository exists. A validation error can also mean access was denied.
    pub(super) fn github_repo_creation_result(status: StatusCode) -> Result<(), NookError> {
        match status {
            StatusCode::CREATED => Ok(()),
            other => Err(Operation::RepositoryCreate.answered(other)),
        }
    }
}

impl TryFrom<StatusCode> for RepositoryLookup {
    type Error = NookError;

    fn try_from(status: StatusCode) -> Result<Self, Self::Error> {
        match status {
            StatusCode::NOT_FOUND => Ok(RepositoryLookup::Missing),
            success if success.is_success() => Ok(RepositoryLookup::Exists),
            other => Err(Operation::RepositoryCheck.answered(other)),
        }
    }
}

impl TryFrom<GitHubContentsResponse<'_>> for RemoteEventRead {
    type Error = NookError;

    fn try_from(response: GitHubContentsResponse<'_>) -> Result<Self, Self::Error> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        match response.status {
            StatusCode::NOT_FOUND => return Ok(Self::Unavailable),
            success if success.is_success() => {}
            other => return Err(Operation::FileRead.answered(other)),
        }
        let file: GitHubFileResponse = serde_json::from_str(response.text)
            .map_err(|error| Operation::FileRead.response_error(error))?;
        let bytes = EventStorageBytes::from(
            STANDARD
                .decode(file.content.replace(['\n', '\r', ' '], ""))
                .map_err(|error| Operation::FileRead.response_error(error))?,
        );
        EventStorageText::try_from(&bytes)
            .map_err(|error| Operation::FileRead.response_error(error))?;
        Ok(Self::Retrieved(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Context;
    use nook_auth2::Base64Failure;
    use nook_core::JsonInputError;
    use nook_core::{
        AnswerDefect, NookFailure, ProviderFailure, ProviderFailureCause, ProviderRequest,
    };
    use std::error::Error;
    use std::str::Utf8Error;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn a_reassigned_login_cannot_inherit_account_bound_cursors() -> anyhow::Result<()> {
        let owner = |node_id: &str| -> anyhow::Result<GitHubOwner> {
            let user = GitHubUserResponse {
                login: "nook_company".into(),
                node_id: node_id.into(),
            };
            Ok(GitHubOwner::try_from(
                GitHubStorageClientGithubUsernameResponse {
                    status: StatusCode::OK,
                    text: &serde_json::to_string(&user)?,
                },
            )?)
        };
        assert_ne!(owner("node_1")?.account, owner("node_2")?.account);
        assert!(owner("").is_err());
        Ok(())
    }

    #[wasm_bindgen_test]
    fn github_username_response_covers_auth_statuses_and_payloads() -> anyhow::Result<()> {
        for status in [StatusCode::UNAUTHORIZED, StatusCode::BAD_GATEWAY] {
            let Err(rejection) = GitHubOwner::try_from(GitHubStorageClientGithubUsernameResponse {
                status,
                text: "private account data",
            }) else {
                anyhow::bail!("expected a rejected user request")
            };
            assert_eq!(
                NookFailure::from(&rejection),
                NookFailure::Provider(ProviderFailure {
                    request: ProviderRequest::GitHub(Operation::AuthenticatedUser),
                    cause: ProviderFailureCause::Answered(status.into()),
                })
            );
            assert!(!rejection.to_string().contains("private account data"));
        }
        assert_eq!(
            GitHubOwner::try_from(GitHubStorageClientGithubUsernameResponse {
                status: StatusCode::OK,
                text: r#"{"login":"nook","node_id":"MDQ6VXNlcjE="}"#
            })?
            .login,
            "nook"
        );
        let Err(malformed) = GitHubOwner::try_from(GitHubStorageClientGithubUsernameResponse {
            status: StatusCode::OK,
            text: "not-json",
        }) else {
            anyhow::bail!("malformed user JSON must fail closed");
        };
        assert!(matches!(
            NookFailure::from(&malformed),
            NookFailure::Provider(ProviderFailure {
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
                ..
            })
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    fn creation_rejection_never_authorizes_an_unverified_repository() -> anyhow::Result<()> {
        GitHubApiResponses::github_repo_creation_result(StatusCode::CREATED)?;
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        let Err(error) = GitHubApiResponses::github_repo_creation_result(status) else {
            anyhow::bail!("repository creation was rejected")
        };
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GitHub(Operation::RepositoryCreate),
                cause: ProviderFailureCause::Answered(status.into()),
            })
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn github_repo_check_result_distinguishes_existing_missing_and_failure() -> anyhow::Result<()> {
        assert_eq!(
            RepositoryLookup::try_from(StatusCode::OK)?,
            RepositoryLookup::Exists
        );
        assert_eq!(
            RepositoryLookup::try_from(StatusCode::NOT_FOUND)?,
            RepositoryLookup::Missing
        );
        let Err(rejection) = RepositoryLookup::try_from(StatusCode::FORBIDDEN) else {
            anyhow::bail!("expected a rejected request")
        };
        assert_eq!(
            NookFailure::from(&rejection),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GitHub(Operation::RepositoryCheck),
                cause: ProviderFailureCause::Answered(StatusCode::FORBIDDEN.into()),
            })
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn github_file_response_covers_missing_protocol_decode_and_utf8_errors() -> anyhow::Result<()> {
        assert!(matches!(
            RemoteEventRead::try_from(GitHubContentsResponse {
                status: StatusCode::NOT_FOUND,
                text: "",
            })?,
            RemoteEventRead::Unavailable
        ));

        let unavailable = RemoteEventRead::try_from(GitHubContentsResponse {
            status: StatusCode::SERVICE_UNAVAILABLE,
            text: "",
        });
        let Err(rejection) = unavailable else {
            anyhow::bail!("expected a rejected request")
        };
        assert_eq!(
            NookFailure::from(&rejection),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GitHub(Operation::FileRead),
                cause: ProviderFailureCause::Answered(StatusCode::SERVICE_UNAVAILABLE.into()),
            })
        );

        let Err(malformed) = RemoteEventRead::try_from(GitHubContentsResponse {
            status: StatusCode::OK,
            text: r#"{"content":{"private-provider-payload":1}}"#,
        }) else {
            anyhow::bail!("invalid file response was accepted")
        };
        assert!(matches!(
            NookFailure::from(&malformed),
            NookFailure::Provider(ProviderFailure {
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
                ..
            })
        ));
        let json = malformed
            .source()
            .context("missing provider failure")?
            .source()
            .context("missing response failure")?
            .source()
            .context("missing JSON classification")?;
        assert!(json.is::<JsonInputError>());
        assert!(!format!("{malformed:?} {malformed} {json}").contains("private-provider-payload"));

        let Err(encoded) = RemoteEventRead::try_from(GitHubContentsResponse {
            status: StatusCode::OK,
            text: r#"{"content":"not base64!"}"#,
        }) else {
            anyhow::bail!("bad base64 was accepted")
        };
        assert!(matches!(
            NookFailure::from(&encoded),
            NookFailure::Provider(ProviderFailure {
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
                ..
            })
        ));
        let base64 = encoded
            .source()
            .context("missing provider failure")?
            .source()
            .context("missing response failure")?
            .source()
            .context("missing base64 classification")?;
        assert!(base64.is::<Base64Failure>());
        assert!(!format!("{encoded:?} {encoded}").contains("not base64!"));
        let Err(invalid_utf8) = RemoteEventRead::try_from(GitHubContentsResponse {
            status: StatusCode::OK,
            text: r#"{"content":"/w=="}"#,
        }) else {
            anyhow::bail!("non-UTF-8 file was accepted")
        };
        assert!(matches!(
            NookFailure::from(&invalid_utf8),
            NookFailure::Provider(ProviderFailure {
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::NotUtf8),
                ..
            })
        ));
        let utf8 = invalid_utf8
            .source()
            .context("missing provider failure")?
            .source()
            .context("missing response failure")?
            .source()
            .context("missing UTF-8 cause")?
            .downcast_ref::<Utf8Error>()
            .context("incorrect UTF-8 cause")?;
        assert_eq!(utf8.valid_up_to(), 0);

        let RemoteEventRead::Retrieved(file) = RemoteEventRead::try_from(GitHubContentsResponse {
            status: StatusCode::OK,
            text: r#"{"content":" b m 9 v a w = =\n"}"#,
        })?
        else {
            anyhow::bail!("valid file payload must decode")
        };
        assert_eq!(file, EventStorageBytes::from(b"nook".to_vec()));
        Ok(())
    }
}
