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
    fn read() -> anyhow::Result<Self> {
        Ok(serde_json::from_str(include_str!(
            "fixtures/authorized.json"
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
fn network_requests_never_include_the_local_key_and_logout_survives_failure() -> anyhow::Result<()>
{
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
    assert!(import.accept(b"{").is_err());
    let logout = import.sign_out("1.0")?.context("cleanup")?;
    assert_eq!(logout.method(), "DELETE");
    logout.validate_sign_out(br#"{"Code":1000}"#)?;
    assert!(logout.validate_sign_out(br#"{"Code":1001}"#).is_err());
    assert!(import.finish().is_err());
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
        assert!(import.accept(&serde_json::to_vec(&fixture.items)?).is_err());
        assert!(import.finish().is_err());
    }
    let mut fixture = Fixture::read()?;
    let mut import = fixture.folder_import()?;
    let outer = fixture
        .folders
        .pointer_mut("/Folders/Folders/1")
        .and_then(Value::as_object_mut)
        .context("parent")?;
    outer.insert("ParentFolderID".into(), json!("inner"));
    assert_eq!(
        import.accept(&serde_json::to_vec(&fixture.folders)?),
        Err(Error::InvalidResponse)
    );
    Ok(())
}
