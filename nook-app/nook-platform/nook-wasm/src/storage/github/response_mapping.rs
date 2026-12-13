//! GitHub REST response decoding and status mapping.

use super::discovery::{GitHubDirectoryListing, GitHubVaultDiscovery, GitHubVaultFile};
use super::{GitHubOwner, Sha256Hex};
use crate::NookError;
use reqwest::StatusCode;
use serde::Deserialize;

use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{AnswerDefect, GitHubRequest as Operation, ProtocolViolation};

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

#[derive(Clone, Copy)]
pub(crate) struct GitHubStorageClientGithubDirectoryListing<'a> {
    pub(crate) status: StatusCode,
    pub(crate) text: &'a str,
    pub(crate) path: &'a str,
}

#[derive(Clone, Copy)]
pub(crate) struct GitHubStorageClientGithubFileResponse<'a> {
    pub(crate) status: StatusCode,
    pub(crate) text: &'a str,
}

impl GitHubApiResponses {
    fn base64_decode(input: &str) -> Result<Vec<u8>, NookError> {
        use base64::{Engine as _, engine::general_purpose};
        general_purpose::STANDARD
            .decode(input)
            .map_err(|_| Operation::FileRead.malformed(AnswerDefect::UnexpectedShape))
    }
}

#[derive(Deserialize)]
struct GitHubFileResponse {
    content: String,
}

#[derive(Deserialize, Debug, PartialEq, Eq, strum::EnumString)]
#[strum(serialize_all = "lowercase")]
#[serde(from = "String")]
enum ContentsKind {
    File,
    Dir,
    Symlink,
    Submodule,
    Other,
}

impl From<String> for ContentsKind {
    fn from(value: String) -> Self {
        value.parse().unwrap_or(Self::Other)
    }
}

#[derive(Deserialize)]
struct GitHubDirEntry {
    name: String,
    #[serde(rename = "type")]
    entry_type: ContentsKind,
}

#[derive(Deserialize)]
#[cfg_attr(test, derive(serde::Serialize))]
struct GitHubUserResponse {
    login: String,
    node_id: String,
}

impl GitHubApiResponses {
    pub(super) fn github_username_response(
        request: GitHubStorageClientGithubUsernameResponse<'_>,
    ) -> Result<GitHubOwner, NookError> {
        let GitHubStorageClientGithubUsernameResponse { status, text } = request;
        match status {
            success if success.is_success() => {}
            other => return Err(Operation::AuthenticatedUser.answered(other)),
        }

        let parsed: GitHubUserResponse = serde_json::from_str(text)
            .map_err(|_| Operation::AuthenticatedUser.malformed(AnswerDefect::UnexpectedShape))?;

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

    pub(super) fn github_repo_check_result(
        status: StatusCode,
    ) -> Result<RepositoryLookup, NookError> {
        match status {
            StatusCode::NOT_FOUND => Ok(RepositoryLookup::Missing),
            success if success.is_success() => Ok(RepositoryLookup::Exists),
            other => Err(Operation::RepositoryCheck.answered(other)),
        }
    }
}

impl GitHubApiResponses {
    pub(super) fn github_directory_listing(
        request: GitHubStorageClientGithubDirectoryListing<'_>,
    ) -> Result<GitHubDirectoryListing, NookError> {
        let GitHubStorageClientGithubDirectoryListing { status, text, path } = request;
        match status {
            StatusCode::NOT_FOUND => return Ok(GitHubDirectoryListing::DirectoryUnavailable),
            success if success.is_success() => {}
            other => return Err(Operation::DirectoryList.answered(other)),
        }
        let entries: Vec<GitHubDirEntry> = serde_json::from_str(text)
            .map_err(|_| Operation::DirectoryList.malformed(AnswerDefect::UnexpectedShape))?;

        Ok(
            if entries
                .iter()
                .any(|item| item.name == path && item.entry_type == ContentsKind::File)
            {
                GitHubDirectoryListing::FileListed
            } else {
                GitHubDirectoryListing::FileUnlisted
            },
        )
    }
}

impl GitHubApiResponses {
    pub(super) fn github_file_response(
        request: GitHubStorageClientGithubFileResponse<'_>,
    ) -> Result<GitHubVaultDiscovery, NookError> {
        let GitHubStorageClientGithubFileResponse { status, text } = request;
        match status {
            StatusCode::NOT_FOUND => return Ok(GitHubVaultDiscovery::FileMissing),
            success if success.is_success() => {}
            other => return Err(Operation::FileRead.answered(other)),
        }
        let parsed: GitHubFileResponse = serde_json::from_str(text)
            .map_err(|_| Operation::FileRead.malformed(AnswerDefect::UnexpectedShape))?;

        let cleaned_content = parsed
            .content
            .replace('\n', "")
            .replace('\r', "")
            .replace(' ', "");
        let decoded_bytes = GitHubApiResponses::base64_decode(&cleaned_content)?;
        let vault_content = String::from_utf8(decoded_bytes)
            .map_err(|_| Operation::FileRead.malformed(AnswerDefect::NotUtf8))?;

        Ok(GitHubVaultDiscovery::FileLoaded(GitHubVaultFile {
            content: vault_content,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nook_core::{NookFailure, ProviderFailure, ProviderFailureCause, ProviderRequest};
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn base64_decode_reports_success_and_serialization_failures() -> anyhow::Result<()> {
        assert_eq!(GitHubApiResponses::base64_decode("bm9vaw==")?, b"nook");
        assert!(matches!(
            GitHubApiResponses::base64_decode("not base64!"),
            Err(NookError::Provider(ProviderFailure {
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
                ..
            }))
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    fn github_response_shapes_decode_expected_file_and_user_fields() -> anyhow::Result<()> {
        let file: GitHubFileResponse = serde_json::from_str(r#"{"content":"bm9vaw=="}"#)?;
        assert_eq!(file.content, "bm9vaw==");

        let user: GitHubUserResponse =
            serde_json::from_str(r#"{"login":"nook","node_id":"MDQ6VXNlcjE="}"#)?;
        assert_eq!(user.login, "nook");
        Ok(())
    }

    #[wasm_bindgen_test]
    fn github_directory_entries_preserve_wire_shape() -> anyhow::Result<()> {
        let entries: Vec<GitHubDirEntry> = serde_json::from_str(
            r#"[{"name":"vault.yaml","type":"file"},{"name":"events","type":"dir"}]"#,
        )?;
        let [first, second] = entries.as_slice() else {
            anyhow::bail!("file and directory fixtures must be present");
        };
        assert_eq!(first.name, "vault.yaml");
        assert_eq!(first.entry_type, ContentsKind::File);
        assert_eq!(second.entry_type, ContentsKind::Dir);

        Ok(())
    }

    #[wasm_bindgen_test]
    fn a_reassigned_login_cannot_inherit_account_bound_cursors() -> anyhow::Result<()> {
        let owner = |node_id: &str| -> anyhow::Result<GitHubOwner> {
            let user = GitHubUserResponse {
                login: "nook_company".into(),
                node_id: node_id.into(),
            };
            Ok(GitHubApiResponses::github_username_response(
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
            let Err(rejection) = GitHubApiResponses::github_username_response(
                GitHubStorageClientGithubUsernameResponse {
                    status,
                    text: "private account data",
                },
            ) else {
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
            GitHubApiResponses::github_username_response(
                GitHubStorageClientGithubUsernameResponse {
                    status: StatusCode::OK,
                    text: r#"{"login":"nook","node_id":"MDQ6VXNlcjE="}"#
                }
            )?
            .login,
            "nook"
        );
        let Err(malformed) = GitHubApiResponses::github_username_response(
            GitHubStorageClientGithubUsernameResponse {
                status: StatusCode::OK,
                text: "not-json",
            },
        ) else {
            anyhow::bail!("malformed user JSON must fail closed");
        };
        assert!(matches!(
            malformed,
            NookError::Provider(ProviderFailure {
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
            GitHubApiResponses::github_repo_check_result(StatusCode::OK)?,
            RepositoryLookup::Exists
        );
        assert_eq!(
            GitHubApiResponses::github_repo_check_result(StatusCode::NOT_FOUND)?,
            RepositoryLookup::Missing
        );
        let Err(rejection) = GitHubApiResponses::github_repo_check_result(StatusCode::FORBIDDEN)
        else {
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
    fn github_directory_listing_covers_missing_errors_and_file_matching() -> anyhow::Result<()> {
        assert_eq!(
            GitHubApiResponses::github_directory_listing(
                GitHubStorageClientGithubDirectoryListing {
                    status: StatusCode::NOT_FOUND,
                    text: "",
                    path: "vault.yaml"
                }
            )?,
            GitHubDirectoryListing::DirectoryUnavailable
        );

        let Err(unavailable) = GitHubApiResponses::github_directory_listing(
            GitHubStorageClientGithubDirectoryListing {
                status: StatusCode::INTERNAL_SERVER_ERROR,
                text: "",
                path: "vault.yaml",
            },
        ) else {
            anyhow::bail!("directory status failures must fail closed");
        };
        assert_eq!(
            NookFailure::from(&unavailable),
            NookFailure::Provider(ProviderFailure {
                request: ProviderRequest::GitHub(Operation::DirectoryList),
                cause: ProviderFailureCause::Answered(StatusCode::INTERNAL_SERVER_ERROR.into()),
            })
        );

        let Err(malformed) = GitHubApiResponses::github_directory_listing(
            GitHubStorageClientGithubDirectoryListing {
                status: StatusCode::OK,
                text: "not-json",
                path: "vault.yaml",
            },
        ) else {
            anyhow::bail!("malformed directory JSON must fail closed");
        };
        assert!(matches!(
            malformed,
            NookError::Provider(ProviderFailure {
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
                ..
            })
        ));

        let listing = r#"[
            {"name":"vault.yaml","type":"file"},
            {"name":"events","type":"dir"}
        ]"#;
        assert_eq!(
            GitHubApiResponses::github_directory_listing(
                GitHubStorageClientGithubDirectoryListing {
                    status: StatusCode::OK,
                    text: listing,
                    path: "vault.yaml"
                }
            )?,
            GitHubDirectoryListing::FileListed
        );
        assert_eq!(
            GitHubApiResponses::github_directory_listing(
                GitHubStorageClientGithubDirectoryListing {
                    status: StatusCode::OK,
                    text: listing,
                    path: "missing.yaml"
                }
            )?,
            GitHubDirectoryListing::FileUnlisted
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn github_file_response_covers_missing_protocol_decode_and_utf8_errors() -> anyhow::Result<()> {
        assert!(matches!(
            GitHubApiResponses::github_file_response(GitHubStorageClientGithubFileResponse {
                status: StatusCode::NOT_FOUND,
                text: "",
            })?,
            GitHubVaultDiscovery::FileMissing
        ));

        let unavailable =
            GitHubApiResponses::github_file_response(GitHubStorageClientGithubFileResponse {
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

        let malformed =
            GitHubApiResponses::github_file_response(GitHubStorageClientGithubFileResponse {
                status: StatusCode::OK,
                text: "not-json",
            });
        assert!(matches!(
            malformed,
            Err(NookError::Provider(ProviderFailure {
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
                ..
            }))
        ));

        let invalid_utf8 =
            GitHubApiResponses::github_file_response(GitHubStorageClientGithubFileResponse {
                status: StatusCode::OK,
                text: r#"{"content":"/w=="}"#,
            });
        assert!(matches!(
            invalid_utf8,
            Err(NookError::Provider(ProviderFailure {
                cause: ProviderFailureCause::MalformedAnswer(AnswerDefect::NotUtf8),
                ..
            }))
        ));

        let GitHubVaultDiscovery::FileLoaded(file) =
            GitHubApiResponses::github_file_response(GitHubStorageClientGithubFileResponse {
                status: StatusCode::OK,
                text: r#"{"content":" b m 9 v a w = =\n"}"#,
            })?
        else {
            panic!("valid file payload must decode")
        };
        assert_eq!(file.content, "nook");
        Ok(())
    }
}
