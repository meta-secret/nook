//! Fixed-origin protocol. No request constructor accepts a host or a decryption key.
use super::{ProtonImportError as Error, Stage};
use serde::Deserialize;
use url::form_urlencoded;
use zeroize::{Zeroize, Zeroizing};

const HOST: &str = "https://pass-api.proton.me";

pub struct ResponseLimit(usize);
impl From<ResponseLimit> for usize {
    fn from(value: ResponseLimit) -> Self {
        value.0
    }
}

pub struct ProtonRequest {
    method: &'static str,
    url: String,
    headers: Vec<(&'static str, Zeroizing<String>)>,
    body: Option<Zeroizing<String>>,
    limit: ResponseLimit,
}

impl ProtonRequest {
    #[must_use]
    pub const fn method(&self) -> &'static str {
        self.method
    }
    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }
    #[must_use]
    pub fn body(&self) -> Option<&str> {
        self.body.as_ref().map(|s| s.as_str())
    }
    pub fn headers(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.headers.iter().map(|(k, v)| (*k, v.as_str()))
    }
    #[must_use]
    pub const fn byte_limit(&self) -> ResponseLimit {
        ResponseLimit(self.limit.0)
    }
    pub(super) fn new(
        version: &str,
        stage: &Stage,
        session: Option<&Session>,
        share: &str,
    ) -> Result<Self, Error> {
        if version.is_empty()
            || version.len() > 64
            || !version
                .split('.')
                .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
        {
            return Err(Error::InvalidResponse);
        }
        let mut headers = vec![
            ("x-pm-appversion", Zeroizing::new(format!("nook@{version}"))),
            (
                "accept",
                Zeroizing::new("application/vnd.protonmail.v1+json".to_owned()),
            ),
        ];
        if let Some(auth) = session {
            headers.push(("x-pm-uid", Zeroizing::new(auth.uid.clone())));
            headers.push((
                "authorization",
                Zeroizing::new(format!("Bearer {}", auth.access_token)),
            ));
        }
        let mut body = None;
        let (method, path) = match stage {
            Stage::Session(token) => {
                headers.push((
                    "content-type",
                    Zeroizing::new("application/json".to_owned()),
                ));
                body = Some(Zeroizing::new(format!(
                    r#"{{"Token":"{}"}}"#,
                    token.as_str()
                )));
                (
                    "POST",
                    "/account/v4/personal-access-token/session".to_owned(),
                )
            }
            Stage::Logout => ("DELETE", "/auth/v4".to_owned()),
            Stage::Shares => ("GET", "/pass/v1/share".to_owned()),
            Stage::Keys(page) => (
                "GET",
                format!("/pass/v1/share/{share}/key?Page={page}&PageSize=100"),
            ),
            Stage::Items(cursor) | Stage::Folders(cursor) => {
                let kind = if matches!(stage, Stage::Items(_)) {
                    "item"
                } else {
                    "folder"
                };
                let mut path = format!("/pass/v1/share/{share}/{kind}?PageSize=100");
                if let Some(token) = cursor {
                    path.push_str("&Since=");
                    path.extend(form_urlencoded::byte_serialize(token.as_bytes()));
                }
                ("GET", path)
            }
            Stage::Done | Stage::Invalid => return Err(Error::InvalidResponse),
        };
        Ok(Self {
            method,
            url: format!("{HOST}{path}"),
            headers,
            body,
            limit: ResponseLimit(stage.limit()),
        })
    }
}

#[derive(Deserialize, Zeroize)]
#[zeroize(drop)]
pub(super) struct Session {
    #[serde(rename = "SessionUID")]
    pub uid: String,
    #[serde(rename = "AccessToken")]
    pub access_token: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Reply {
    pub code: u32,
    pub session: Option<Session>,
    pub shares: Option<Vec<Share>>,
    pub share_keys: Option<Keys>,
    pub items: Option<Items>,
    pub folders: Option<Folders>,
}
#[derive(Deserialize)]
pub(super) struct Share {
    #[serde(rename = "ShareID")]
    pub id: String,
    #[serde(rename = "TargetType")]
    pub target: u32,
    #[serde(rename = "GroupID")]
    pub group: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Keys {
    pub keys: Vec<Rotation>,
    pub total: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Rotation {
    pub key_rotation: u32,
    pub key: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Items {
    pub revisions_data: Vec<Item>,
    pub last_token: Option<String>,
    pub total: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Item {
    #[serde(rename = "ItemID")]
    pub id: String,
    pub state: u32,
    pub content_format_version: u32,
    pub key_rotation: u32,
    #[serde(rename = "FolderID")]
    pub folder: Option<String>,
    #[serde(rename = "ItemKey")]
    pub wrapped_key: Option<String>,
    pub content: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Folders {
    #[serde(rename = "Folders")]
    pub entries: Vec<Folder>,
    pub last_token: Option<String>,
    pub total: Option<usize>,
}
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(super) struct Folder {
    #[serde(rename = "FolderID")]
    pub id: String,
    #[serde(rename = "ParentFolderID")]
    pub parent: Option<String>,
    pub key_rotation: u32,
    #[serde(rename = "FolderKey")]
    pub wrapped_key: String,
    pub content_format_version: u32,
    pub content: String,
}
impl ProtonRequest {
    /// # Errors
    /// A non-empty logout reply must acknowledge termination of the temporary session.
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: borrows the Proton sign-out response bytes"
        )
    )]
    pub fn validate_sign_out(&self, bytes: &[u8]) -> Result<(), Error> {
        if self.method != "DELETE" || bytes.len() > self.limit.0 {
            return Err(Error::InvalidResponse);
        }
        let reply: Reply = serde_json::from_slice(bytes).map_err(|_| Error::InvalidResponse)?;
        if reply.code != 1000 {
            return Err(Error::Unauthorized);
        }
        Ok(())
    }
}
