//! GitHub-backed storage adapter.
//!
//! Provides the small subset of the GitHub REST API the wasm session
//! needs: lookup the authenticated user's login, ensure the vault repo
//! exists and fetch files. Guarded commits live in the event adapter.
//! Failures retain the typed operation and status without a URL or response body.

mod create_request;
use create_request::GithubRepositoryCreateRequest;
mod response_mapping;
use crate::storage::provider_request::ProviderRequestExt;
use nook_core::{GitHubRequest as Operation, ProtocolViolation};
use response_mapping::GitHubApiResponses;
use response_mapping::{GitHubStorageClientGithubUsernameResponse, RepositoryLookup};

use js_sys::Date;
use nook_core::{ProviderSecretText, Sha256Hex};
use reqwest::header::{ACCEPT, HeaderMap, HeaderName, HeaderValue, USER_AGENT};
use reqwest::{Client, Method, RequestBuilder};

use crate::NookError;
/// A GitHub API client: every request carries GitHub's API headers and this
/// browser's token as its bearer credential.
pub(crate) struct GitHubStorageClient<'a> {
    client: Client,
    token: &'a ProviderSecretText,
}

/// One GitHub API request line.
pub(crate) struct GitHubRequest<'a> {
    pub(crate) method: Method,
    pub(crate) url: &'a str,
}

impl<'a> GitHubStorageClient<'a> {
    const ACCEPT: &'static str = "application/vnd.github+json";
    const API_VERSION_HEADER: &'static str = "x-github-api-version";
    const API_VERSION: &'static str = "2022-11-28";
    const USER_AGENT: &'static str = "nook-wasm";

    pub(crate) fn new(token: &'a ProviderSecretText) -> Result<Self, NookError> {
        Ok(Self {
            client: Client::builder()
                .default_headers(Self::default_headers())
                .build()
                .map_err(|error| Operation::ClientSetup.transport(error))?,
            token,
        })
    }

    /// The headers every GitHub request carries.
    fn default_headers() -> HeaderMap {
        HeaderMap::from_iter([
            (ACCEPT, HeaderValue::from_static(Self::ACCEPT)),
            (
                HeaderName::from_static(Self::API_VERSION_HEADER),
                HeaderValue::from_static(Self::API_VERSION),
            ),
            (USER_AGENT, HeaderValue::from_static(Self::USER_AGENT)),
        ])
    }

    /// One request with the token as its bearer credential.
    pub(crate) fn call(&self, request: GitHubRequest<'_>) -> RequestBuilder {
        self.client
            .request(request.method, request.url)
            .bearer_auth(self.token.expose())
    }
}

pub(super) use response_mapping::GitHubContentsResponse;

impl GitHubStorageClient<'_> {
    pub(super) fn github_cache_bust_url(url: &str) -> String {
        let stamp = Date::now();
        if url.contains('?') {
            format!("{url}&_={stamp}")
        } else {
            format!("{url}?_={stamp}")
        }
    }
}

pub(crate) struct GitHubOwner {
    pub(crate) login: String,
    pub(crate) account: Sha256Hex,
}

impl GitHubStorageClient<'_> {
    pub(crate) async fn fetch_github_username(&self) -> Result<String, NookError> {
        Ok(self.authenticated_owner().await?.login)
    }
    pub(crate) async fn authenticated_owner(&self) -> Result<GitHubOwner, NookError> {
        let response = self
            .call(GitHubRequest {
                method: Method::GET,
                url: &Self::github_cache_bust_url("https://api.github.com/user"),
            })
            .send()
            .await
            .map_err(|error| Operation::AuthenticatedUser.transport(error))?;

        let status = response.status();
        let text = Operation::AuthenticatedUser.response_text(response).await?;
        GitHubApiResponses::github_username_response(GitHubStorageClientGithubUsernameResponse {
            status,
            text: &text,
        })
    }
}

impl GitHubStorageClient<'_> {
    pub(crate) async fn ensure_github_repo_exists(&self, repo: &str) -> Result<(), NookError> {
        let check_url = format!("https://api.github.com/repos/{repo}");
        let check = self
            .call(GitHubRequest {
                method: Method::GET,
                url: &check_url,
            })
            .send()
            .await
            .map_err(|error| Operation::RepositoryCheck.transport(error))?;

        if let RepositoryLookup::Exists =
            GitHubApiResponses::github_repo_check_result(check.status())?
        {
            return Ok(());
        }

        let repo_name = repo.split('/').nth(1).ok_or_else(|| {
            Operation::RepositoryCheck.protocol(ProtocolViolation::InvalidRepository)
        })?;

        self.post_private_repository(repo_name).await
    }

    /// Explicitly create a new repository. A collision never authorizes a write.
    pub(crate) async fn create_new_repository(
        &self,
        name: &nook_core::GithubRepoName,
    ) -> Result<(), NookError> {
        self.post_private_repository(name.as_str()).await
    }

    async fn post_private_repository(&self, repo_name: &str) -> Result<(), NookError> {
        let body = GithubRepositoryCreateRequest {
            name: repo_name,
            description: "Nook encrypted vault",
            private: true,
            auto_init: true,
        };

        let create = self
            .call(GitHubRequest {
                method: Method::POST,
                url: "https://api.github.com/user/repos",
            })
            .json(&body)
            .send()
            .await
            .map_err(|error| Operation::RepositoryCreate.transport(error))?;

        GitHubApiResponses::github_repo_creation_result(create.status())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_fixtures::WasmFixture;
    use reqwest::header::AUTHORIZATION;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    fn cache_busting_appends_the_right_separator() {
        let without_query =
            GitHubStorageClient::github_cache_bust_url("https://api.github.com/repos/example");
        assert!(without_query.starts_with("https://api.github.com/repos/example?_="));
        let with_query = GitHubStorageClient::github_cache_bust_url(
            "https://api.github.com/repos/example?ref=main",
        );
        assert!(with_query.starts_with("https://api.github.com/repos/example?ref=main&_="));
    }

    #[wasm_bindgen_test]
    fn every_request_pins_the_github_api_and_carries_the_token() -> anyhow::Result<()> {
        let headers = GitHubStorageClient::default_headers();
        assert_eq!(
            headers.get(ACCEPT).map(HeaderValue::as_bytes),
            Some(&b"application/vnd.github+json"[..])
        );
        assert_eq!(
            headers
                .get("x-github-api-version")
                .map(HeaderValue::as_bytes),
            Some(&b"2022-11-28"[..])
        );
        assert_eq!(
            headers.get(USER_AGENT).map(HeaderValue::as_bytes),
            Some(&b"nook-wasm"[..])
        );
        let token = WasmFixture::secret("TEST-ONLY-pat")?;
        let request = GitHubStorageClient::new(&token)?
            .call(GitHubRequest {
                method: Method::GET,
                url: "https://api.github.com/user",
            })
            .build()?;
        assert_eq!(
            request
                .headers()
                .get(AUTHORIZATION)
                .map(HeaderValue::as_bytes),
            Some(&b"Bearer TEST-ONLY-pat"[..])
        );
        Ok(())
    }
}
