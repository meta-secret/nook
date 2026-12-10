//! One-shot, read-only Proton Pass migration. Only a completed authenticated
//! snapshot can be converted into Nook secrets. The transport owns cancellation.
mod content;
mod crypto;
mod protocol;

use ProtonImportError as Error;
use content::LoginContent;
use crypto::Key;
use nook_core::{SecretImportSourceRecordCount, SecretImportUnsupportedRecordCount, SecretValue};
use protocol::{Folder, Item, Reply, Session};
pub use protocol::{ProtonRequest, ResponseLimit};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::mem;
use zeroize::{Zeroize, Zeroizing};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProtonImportError {
    #[error("Invalid Proton Pass access token")]
    InvalidToken,
    #[error("Malformed or incomplete Proton Pass response")]
    InvalidResponse,
    #[error("Proton Pass authorization failed")]
    Unauthorized,
    #[error("Unsupported Proton Pass grant or format")]
    Unsupported,
    #[error("Proton Pass authentication tag or key invalid")]
    DecryptionFailed,
    #[error("Proton Pass import limit exceeded")]
    LimitExceeded,
}

pub struct ProtonImportPlan {
    pub items: Vec<SecretValue>,
    pub source_count: SecretImportSourceRecordCount,
    pub skipped_unsupported: SecretImportUnsupportedRecordCount,
    pub skipped_deleted: SecretImportUnsupportedRecordCount,
}
impl Drop for ProtonImportPlan {
    fn drop(&mut self) {
        for item in &mut self.items {
            item.zeroize_plaintext();
        }
    }
}

enum Stage {
    Session(Zeroizing<String>),
    Shares,
    Keys(usize),
    Items(Option<String>),
    Folders(Option<String>),
    Done,
    Invalid,
    Logout,
}
impl Stage {
    const fn limit(&self) -> usize {
        match self {
            Self::Session(_) | Self::Logout => 64 * 1024,
            Self::Shares | Self::Keys(_) => 1024 * 1024,
            _ => 8 * 1024 * 1024,
        }
    }
}

#[derive(Default)]
struct Pages {
    seen: BTreeSet<String>,
    total: Option<usize>,
}
impl Pages {
    fn more(
        &mut self,
        count: usize,
        current: usize,
        total: Option<usize>,
        next: Option<&str>,
    ) -> Result<bool, Error> {
        if current > 100 {
            return Err(Error::LimitExceeded);
        }
        if let Some(n) = total
            && self.total.replace(n).is_some_and(|previous| previous != n)
        {
            return Err(Error::InvalidResponse);
        }
        let more = next.is_some_and(|s| !s.is_empty());
        if self.total.is_some_and(|n| count > n || more != (count < n)) {
            return Err(Error::InvalidResponse);
        }
        if let Some(cursor) = next.filter(|s| !s.is_empty())
            && (current == 0 || cursor.len() > 1024 || !self.seen.insert(cursor.to_owned()))
        {
            return Err(Error::InvalidResponse);
        }
        Ok(more)
    }
}

#[derive(Default)]
struct Vault {
    id: String,
    keys: BTreeMap<u32, Key>,
    items: BTreeMap<String, Item>,
    folders: BTreeMap<String, Folder>,
    pages: Pages,
}

#[derive(prost::Message, Zeroize)]
#[zeroize(drop)]
#[prost(skip_debug)]
struct FolderData {
    #[prost(string, tag = "1")]
    name: String,
}

impl Vault {
    fn admit_id(id: &str) -> Result<(), Error> {
        if id.is_empty()
            || id.len() > 512
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'=' | b'+'))
        {
            return Err(Error::InvalidResponse);
        }
        Ok(())
    }
    fn folder_keys(&mut self) -> Result<BTreeMap<String, (u32, Key)>, Error> {
        use prost::Message as _;
        let mut opened: BTreeMap<String, (u32, Key)> = BTreeMap::new();
        while let Some((_, folder)) = self.folders.first_key_value() {
            let mut id = folder.id.clone();
            let mut path = BTreeSet::new();
            while let Some(parent) = self.folders.get(&id).and_then(|f| f.parent.as_ref()) {
                if opened.contains_key(parent) {
                    break;
                }
                if !path.insert(id.clone()) {
                    return Err(Error::InvalidResponse);
                }
                id.clone_from(parent);
            }
            let row = self.folders.remove(&id).ok_or(Error::InvalidResponse)?;
            if row.content_format_version != 1 {
                return Err(Error::Unsupported);
            }
            if row.content.len() > 64 * 1024 {
                return Err(Error::LimitExceeded);
            }
            let wrapping = match row.parent {
                Some(parent) => opened.get(&parent).map(|(_, key)| key),
                None => self.keys.get(&row.key_rotation),
            }
            .ok_or(Error::InvalidResponse)?;
            let key = wrapping.unwrap_key(&row.wrapped_key, b"key.folder.pass.proton")?;
            let data = key.open(&row.content, b"content.folder.pass.proton")?;
            FolderData::decode(data.as_slice()).map_err(|_| Error::InvalidResponse)?;
            opened.insert(id, (row.key_rotation, key));
        }
        Ok(opened)
    }

    fn append(
        &mut self,
        plan: &mut ProtonImportPlan,
        deleted: &mut usize,
        unsupported: &mut usize,
    ) -> Result<(), Error> {
        let folders = self.folder_keys()?;
        for item in self.items.values() {
            match item.state {
                1 => {}
                2 => {
                    *deleted += 1;
                    continue;
                }
                _ => return Err(Error::Unsupported),
            }
            if !(1..=8).contains(&item.content_format_version) {
                return Err(Error::Unsupported);
            }
            let parent = match &item.folder {
                Some(id) => folders
                    .get(id)
                    .filter(|(rotation, _)| *rotation == item.key_rotation)
                    .map(|(_, key)| key),
                None => self.keys.get(&item.key_rotation),
            }
            .ok_or(Error::InvalidResponse)?;
            let key = parent.unwrap_key(
                item.wrapped_key.as_deref().ok_or(Error::Unsupported)?,
                b"itemkey",
            )?;
            let plaintext = key.open(&item.content, b"itemcontent")?;
            let stable_id = format!("{}:{}", self.id, item.id);
            match LoginContent::decode(&plaintext, &stable_id)? {
                Some(login) => plan.items.push(SecretValue::Login(login)),
                None => *unsupported += 1,
            }
        }
        Ok(())
    }
}

/// The local half of the PAT is never included in a transport request.
pub struct ProtonImport {
    key: Key,
    session: Option<Session>,
    stage: Stage,
    shares: VecDeque<String>,
    vault: Vault,
    plan: ProtonImportPlan,
    deleted: usize,
    unsupported: usize,
    source: usize,
    bytes: usize,
    requests: usize,
}
impl ProtonImport {
    /// # Errors
    /// Rejects malformed PAT credentials before creating a network request.
    pub fn start(pat: &str) -> Result<Self, Error> {
        let (token, key) = Key::parse(pat)?;
        Ok(Self {
            key,
            session: None,
            stage: Stage::Session(token),
            shares: VecDeque::new(),
            vault: Vault::default(),
            plan: ProtonImportPlan {
                items: Vec::new(),
                source_count: 0.into(),
                skipped_deleted: 0.into(),
                skipped_unsupported: 0.into(),
            },
            deleted: 0,
            unsupported: 0,
            source: 0,
            bytes: 0,
            requests: 0,
        })
    }
    /// # Errors
    /// Rejects invalid application versions and aborted imports.
    pub fn request(&self, version: &str) -> Result<Option<ProtonRequest>, Error> {
        if matches!(self.stage, Stage::Done) {
            return Ok(None);
        }
        ProtonRequest::new(version, &self.stage, self.session.as_ref(), &self.vault.id).map(Some)
    }
    /// # Errors
    /// Rejects an invalid application version. Available even after a failed page.
    pub fn sign_out(&self, version: &str) -> Result<Option<ProtonRequest>, Error> {
        self.session
            .as_ref()
            .map(|session| ProtonRequest::new(version, &Stage::Logout, Some(session), ""))
            .transpose()
    }
    fn advance(&mut self) -> Stage {
        self.vault = Vault::default();
        if let Some(id) = self.shares.pop_front() {
            self.vault.id = id;
            Stage::Keys(0)
        } else {
            Stage::Done
        }
    }
    /// # Errors
    /// Rejects invalid, oversized, unauthenticated or inconsistent pages. A failure
    /// invalidates the entire snapshot, including any earlier successfully opened vault.
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: borrows the Proton response bytes"
        )
    )]
    pub fn accept(&mut self, bytes: &[u8]) -> Result<(), Error> {
        let stage = mem::replace(&mut self.stage, Stage::Invalid);
        if bytes.len() > stage.limit() {
            return Err(Error::LimitExceeded);
        }
        self.bytes += bytes.len();
        self.requests += 1;
        if self.bytes > 32 * 1024 * 1024 || self.requests > 512 {
            return Err(Error::LimitExceeded);
        }
        let reply: Reply = serde_json::from_slice(bytes).map_err(|_| Error::InvalidResponse)?;
        if reply.code != 1000 {
            return Err(Error::Unauthorized);
        }
        self.stage = match stage {
            Stage::Session(_) => {
                let session = reply.session.ok_or(Error::InvalidResponse)?;
                if [&session.uid, &session.access_token].iter().any(|s| {
                    s.is_empty() || s.len() > 8192 || !s.bytes().all(|b| b.is_ascii_graphic())
                }) {
                    return Err(Error::InvalidResponse);
                }
                self.session = Some(session);
                Stage::Shares
            }
            Stage::Shares => {
                let shares = reply.shares.ok_or(Error::InvalidResponse)?;
                if shares.len() > 32 {
                    return Err(Error::LimitExceeded);
                }
                for share in shares {
                    if share.target != 1 || share.group.is_some() {
                        return Err(Error::Unsupported);
                    }
                    Vault::admit_id(&share.id)?;
                    if self.shares.contains(&share.id) {
                        return Err(Error::InvalidResponse);
                    }
                    self.shares.push_back(share.id);
                }
                self.advance()
            }
            Stage::Keys(page) => {
                let rows = reply.share_keys.ok_or(Error::InvalidResponse)?;
                let count = rows.keys.len();
                if count > 100 || self.vault.keys.len() + count > 128 {
                    return Err(Error::LimitExceeded);
                }
                for row in rows.keys {
                    let key = self.key.unwrap_key(&row.key, b"sharekey")?;
                    if self.vault.keys.insert(row.key_rotation, key).is_some() {
                        return Err(Error::InvalidResponse);
                    }
                }
                let loaded = self.vault.keys.len();
                if loaded == 0 {
                    return Err(Error::InvalidResponse);
                }
                let next = (count == 100 && rows.total != Some(loaded)).then_some("more");
                if self.vault.pages.more(loaded, count, rows.total, next)? {
                    Stage::Keys(page + 1)
                } else {
                    self.vault.pages = Pages::default();
                    Stage::Items(None)
                }
            }
            Stage::Items(_) => self.items(reply.items.ok_or(Error::InvalidResponse)?)?,
            Stage::Folders(_) => self.folders(reply.folders.ok_or(Error::InvalidResponse)?)?,
            Stage::Done | Stage::Invalid | Stage::Logout => return Err(Error::InvalidResponse),
        };
        Ok(())
    }

    fn items(&mut self, rows: protocol::Items) -> Result<Stage, Error> {
        let count = rows.revisions_data.len();
        self.source += count;
        if self.source > 10_000 {
            return Err(Error::LimitExceeded);
        }
        for row in rows.revisions_data {
            Vault::admit_id(&row.id)?;
            if self.vault.items.insert(row.id.clone(), row).is_some() {
                return Err(Error::InvalidResponse);
            }
        }
        if self.vault.pages.more(
            self.vault.items.len(),
            count,
            rows.total,
            rows.last_token.as_deref(),
        )? {
            return Ok(Stage::Items(rows.last_token));
        }
        if self
            .vault
            .items
            .values()
            .any(|item| item.state == 1 && item.folder.is_some())
        {
            self.vault.pages = Pages::default();
            return Ok(Stage::Folders(None));
        }
        self.complete_vault()
    }

    fn folders(&mut self, rows: protocol::Folders) -> Result<Stage, Error> {
        let count = rows.entries.len();
        if self.vault.folders.len() + count > 1024 {
            return Err(Error::LimitExceeded);
        }
        for row in rows.entries {
            Vault::admit_id(&row.id)?;
            if self.vault.folders.insert(row.id.clone(), row).is_some() {
                return Err(Error::InvalidResponse);
            }
        }
        if self.vault.pages.more(
            self.vault.folders.len(),
            count,
            rows.total,
            rows.last_token.as_deref(),
        )? {
            return Ok(Stage::Folders(rows.last_token));
        }
        self.complete_vault()
    }

    fn complete_vault(&mut self) -> Result<Stage, Error> {
        self.vault
            .append(&mut self.plan, &mut self.deleted, &mut self.unsupported)?;
        Ok(self.advance())
    }

    /// # Errors
    /// An incomplete or invalid snapshot can never yield a partial plan.
    pub fn finish(mut self) -> Result<ProtonImportPlan, Error> {
        if !matches!(self.stage, Stage::Done) {
            return Err(Error::InvalidResponse);
        }
        self.plan.source_count = self.source.into();
        self.plan.skipped_deleted = self.deleted.into();
        self.plan.skipped_unsupported = self.unsupported.into();
        Ok(self.plan)
    }
}

#[cfg(test)]
mod tests {
    //! Known answers generated independently with Node-compatible AES-GCM and
    //! hand-encoded protobuf fields. The PAT and all credentials are synthetic.
    use super::{Error, ProtonImport, SecretValue};
    use anyhow::Context;
    use serde::Deserialize;
    use serde_json::{Value, json};

    #[derive(Deserialize)]
    struct Fixture {
        pat: String,
        session: Value,
        shares: Value,
        keys: Value,
        items: Value,
        folders: Value,
        #[serde(rename = "folderItemKey")]
        folder_key: String,
    }

    impl Fixture {
        fn verify_rejection(response: Result<(), Error>, expected: &Error) -> anyhow::Result<()> {
            match response {
                Err(error) => {
                    assert_eq!(&error, expected);
                    Ok(())
                }
                Ok(()) => anyhow::bail!("invalid source page accepted"),
            }
        }

        fn read() -> anyhow::Result<Self> {
            Ok(serde_json::from_str(include_str!(
                "proton_pass/fixtures/authorized.json"
            ))?)
        }
        fn unlocked(&self) -> anyhow::Result<ProtonImport> {
            let mut import = ProtonImport::start(&self.pat)?;
            for page in [&self.session, &self.shares, &self.keys] {
                import.accept(&serde_json::to_vec(page)?)?;
            }
            Ok(import)
        }
        fn folder_import(&mut self) -> anyhow::Result<ProtonImport> {
            let mut import = self.unlocked()?;
            *self
                .items
                .pointer_mut("/Items/RevisionsData/0/FolderID")
                .context("folder")? = json!("inner");
            *self
                .items
                .pointer_mut("/Items/RevisionsData/0/ItemKey")
                .context("key")? = json!(self.folder_key);
            import.accept(&serde_json::to_vec(&self.items)?)?;
            Ok(import)
        }
    }

    #[test]
    fn network_requests_never_include_the_local_key_and_logout_survives_failure()
    -> anyhow::Result<()> {
        let fixture = Fixture::read()?;
        let mut import = ProtonImport::start(&fixture.pat)?;
        let (token, key) = fixture.pat.split_once("::").context("PAT")?;
        assert!(ProtonImport::start(token).is_err());
        assert!(ProtonImport::start(&fixture.pat.replace("pst_", "pst/")).is_err());
        assert!(import.sign_out("1.0")?.is_none());
        for (page, path) in [
            (
                &fixture.session,
                "/account/v4/personal-access-token/session",
            ),
            (&fixture.shares, "/pass/v1/share"),
            (
                &fixture.keys,
                "/pass/v1/share/vault-test/key?Page=0&PageSize=100",
            ),
        ] {
            let request = import.request("1.0")?.context("request")?;
            assert_eq!(request.url(), format!("https://pass-api.proton.me{path}"));
            assert!(request.headers().all(|(_, v)| !v.contains(key)));
            if let Some(body) = request.body() {
                assert_eq!(serde_json::from_str::<Value>(body)?, json!({"Token":token}));
            } else {
                assert!(
                    request
                        .headers()
                        .any(|(k, v)| k == "authorization" && v == "Bearer test-access")
                );
            }
            import.accept(&serde_json::to_vec(page)?)?;
        }
        Fixture::verify_rejection(import.accept(b"{"), &Error::InvalidResponse)?;
        let logout = import.sign_out("1.0")?.context("cleanup")?;
        assert_eq!(logout.method(), "DELETE");
        logout.validate_sign_out(br#"{"Code":1000}"#)?;
        assert!(logout.validate_sign_out(br#"{"Code":1001}"#).is_err());
        assert!(matches!(import.finish(), Err(Error::InvalidResponse)));
        Ok(())
    }

    #[test]
    fn selected_rotation_unlocks_direct_and_nested_folder_logins() -> anyhow::Result<()> {
        for nested in [false, true] {
            let mut fixture = Fixture::read()?;
            let mut import = if nested {
                fixture.folder_import()?
            } else {
                fixture.unlocked()?
            };
            let page = if nested {
                &fixture.folders
            } else {
                &fixture.items
            };
            import.accept(&serde_json::to_vec(page)?)?;
            assert!(import.request("1.0")?.is_none());
            let plan = import.finish()?;
            let [SecretValue::Login(login)] = plan.items.as_slice() else {
                anyhow::bail!("expected one login")
            };
            assert_eq!(login.username, "alice");
            assert_eq!(login.password, "proton-demo-password");
            assert_eq!(usize::from(plan.source_count), 1);
        }
        Ok(())
    }

    #[test]
    fn altered_envelopes_unknown_versions_and_incomplete_pages_fail_closed() -> anyhow::Result<()> {
        for (path, bad) in [
            ("/Items/Total", json!(2)),
            ("/Items/RevisionsData/0/ContentFormatVersion", json!(99)),
            ("/Items/RevisionsData/0/KeyRotation", json!(1)),
            ("/Items/RevisionsData/0/ItemKey", json!("A".repeat(80))),
            ("/Items/RevisionsData/0/Content", json!("A".repeat(80))),
        ] {
            let mut fixture = Fixture::read()?;
            let mut import = fixture.unlocked()?;
            *fixture.items.pointer_mut(path).context("field")? = bad;
            let page = serde_json::to_vec(&fixture.items)?;

            let expected = match path {
                "/Items/Total" => Error::InvalidResponse,
                "/Items/RevisionsData/0/ContentFormatVersion" => Error::Unsupported,
                _ => Error::DecryptionFailed,
            };
            Fixture::verify_rejection(import.accept(&page), &expected)?;
            assert!(matches!(import.finish(), Err(Error::InvalidResponse)));
        }
        let mut fixture = Fixture::read()?;
        let mut import = fixture.folder_import()?;
        let outer = fixture
            .folders
            .pointer_mut("/Folders/Folders/1")
            .and_then(Value::as_object_mut)
            .context("parent")?;
        outer.insert("ParentFolderID".into(), json!("inner"));
        Fixture::verify_rejection(
            import.accept(&serde_json::to_vec(&fixture.folders)?),
            &Error::InvalidResponse,
        )?;
        assert!(matches!(import.finish(), Err(Error::InvalidResponse)));
        Ok(())
    }
}
