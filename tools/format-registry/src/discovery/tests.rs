use super::*;
use std::process::Command;

fn write(root: &Path, path: &str, body: &str) -> Result<()> {
    let path = root.join(path);
    fs::create_dir_all(
        path.parent()
            .ok_or_else(|| err("missing fixture directory"))?,
    )?;
    fs::write(path, body)?;
    Ok(())
}

fn compiler_graph(root: &Path, target: &str) -> Result<Graph> {
    let mut graph = Graph::default();
    for path in compiler::documents(
        &root.join("Cargo.toml"),
        Some("nook-wasm"),
        target,
        &mut BTreeSet::new(),
        Some(&root.join("target")),
    )? {
        document::add_document(&mut graph, &serde_json::from_slice(&fs::read(path)?)?)?;
    }
    Ok(graph)
}

/// Compile real path dependencies with hidden, unreferenced private types. The compiler
/// must distinguish two traits with the same short name and resolve a cross-crate alias.
#[test]
fn compiler_finds_private_impls_and_newly_reachable_unregistered_enum() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    write(
        root,
        "Cargo.toml",
        "[workspace]\nmembers=['app','models','common','orphan']\nresolver='2'",
    )?;
    write(
        root,
        "common/Cargo.toml",
        "[package]\nname='nook-app-common'\nversion='0.1.0'\nedition='2024'",
    )?;
    write(
        root,
        "common/src/lib.rs",
        "pub mod versioned { pub trait Versioned {const ID:&'static str;const VERSION:&'static str;} }",
    )?;
    write(
        root,
        "models/Cargo.toml",
        "[package]\nname='models'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nnook-app-common={path='../common'}\nserde={version='1',features=['derive']}",
    )?;
    write(
        root,
        "models/src/lib.rs",
        r#"
use nook_app_common::versioned::Versioned;
#[doc(hidden)] struct Private;
impl Versioned for Private {const ID:&'static str="hidden";const VERSION:&'static str="1.0.0";}
#[cfg(not(target_arch="wasm32"))] struct HostOnly;
#[cfg(not(target_arch="wasm32"))] impl Versioned for HostOnly {const ID:&'static str="host";const VERSION:&'static str="1.0.0";}
enum Unused { A }
impl Versioned for Unused {const ID:&'static str="unused";const VERSION:&'static str="1.0.0";}
pub enum Unregistered { A }
pub type Nested = Option<Vec<Unregistered>>;
#[derive(serde::Deserialize)] enum OnlyOnWire { Tag }
#[derive(serde::Deserialize)] struct Wire(OnlyOnWire);
#[derive(serde::Deserialize)] #[serde(try_from="Wire")] pub struct Converted;
impl TryFrom<Wire> for Converted {type Error=String; fn try_from(_:Wire)->Result<Self,String>{Ok(Self)} }

pub mod unrelated {pub trait Versioned {} impl Versioned for super::Unregistered {}}
"#,
    )?;
    write(
        root,
        "app/Cargo.toml",
        "[package]\nname='nook-wasm'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nmodels={path='../models'}\nnook-app-common={path='../common'}",
    )?;
    write(
        root,
        "orphan/Cargo.toml",
        "[package]\nname='orphan'\nversion='0.1.0'\nedition='2024'\n[dependencies]\nnook-app-common={path='../common'}",
    )?;
    write(
        root,
        "orphan/src/lib.rs",
        r#"struct OtherwiseUnlinked; impl nook_app_common::versioned::Versioned for OtherwiseUnlinked {const ID:&'static str="unlinked"; const VERSION:&'static str="1.0.0";}"#,
    )?;
    let app = r#"
struct Root(models::Nested);
impl nook_app_common::versioned::Versioned for Root {
    const ID:&'static str="root";const VERSION:&'static str="1.0.0";
}
"#;
    write(root, "app/src/lib.rs", app)?;
    let output = Command::new("cargo")
        .current_dir(root)
        .args(["generate-lockfile", "--offline"])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let graph = compiler_graph(root, compiler::WEB_TARGET)?;
    let found: Vec<_> = graph.versions.keys().map(String::as_str).collect();
    assert_eq!(
        found,
        ["models::Private", "models::Unused", "nook_wasm::Root"]
    );
    assert!(
        compiler_graph(root, &compiler::host_target()?)?
            .versions
            .contains_key("models::HostOnly")
    );
    let mut workspace = Graph::default();
    extend_graph(
        &mut workspace,
        compiler::documents(
            &root.join("Cargo.toml"),
            None,
            &compiler::host_target()?,
            &mut BTreeSet::new(),
            Some(&root.join("target")),
        )?,
    )?;
    assert!(workspace.versions.contains_key("orphan::OtherwiseUnlinked"));
    let converted = inventory(root, &graph, &[("fixture", "models::Converted")])
        .err()
        .ok_or_else(|| err("expected missing converter enum"))?;
    assert!(
        converted
            .to_string()
            .contains("unregistered durable enum models::OnlyOnWire"),
        "{converted}"
    );
    let roots = [("fixture", "nook_wasm::Root")];
    let failure = inventory(root, &graph, &roots)
        .err()
        .ok_or_else(|| err("expected coverage error"))?;
    assert!(
        failure
            .to_string()
            .contains("unregistered durable enum models::Unregistered"),
        "{failure}"
    );
    let models = fs::read_to_string(root.join("models/src/lib.rs"))?;
    let fixed = format!(
        "{models}\nimpl Versioned for Unregistered {{const ID:&'static str=\"added\";const VERSION:&'static str=\"1.0.0\";}}"
    );
    write(root, "models/src/lib.rs", &fixed)?;
    let baseline = inventory(root, &compiler_graph(root, compiler::WEB_TARGET)?, &roots)?;
    let by_id = |list: Vec<DiscoveredType>| {
        list.into_iter()
            .map(|item| (item.id, item.wire))
            .collect::<BTreeMap<_, _>>()
    };
    let before = by_id(baseline);
    write(
        root,
        "models/src/lib.rs",
        &fixed.replace(
            "enum Unregistered { A }",
            "enum Unregistered { A, B(String) }",
        ),
    )?;
    let after = by_id(inventory(
        root,
        &compiler_graph(root, compiler::WEB_TARGET)?,
        &roots,
    )?);
    assert_ne!(before["added"], after["added"]);
    assert_eq!(before["root"], after["root"]);
    Ok(())
}

#[test]
fn serde_names_include_directional_renames_and_field_names() -> Result<()> {
    let definition = json!({"kind":"enum","name":"Shape","attrs":["#[serde(tag = \"kind\", rename_all = \"kebab-case\", rename_all_fields = \"camelCase\")]"],
        "variants":[{"name":"FirstChoice","attrs":[],"body":{"style":"struct","fields":[{"name":"wire_field","attrs":[],"ty":{"primitive":"i32"}}]}},
                   {"name":"OtherChoice","attrs":["#[serde(rename(serialize = \"out\", deserialize = \"in\"))]"],"body":{"style":"unit","fields":[]}}]});
    let parsed = serde_model::definition(&definition)?;
    assert_eq!(parsed["serdeNames"][0]["write"], "first-choice");
    assert_eq!(parsed["serdeNames"][0]["fields"][0]["read"], "wireField");
    assert_eq!(parsed["serdeNames"][1]["read"], "in");
    assert_eq!(parsed["serdeNames"][1]["write"], "out");
    Ok(())
}

#[test]
fn new_custom_field_codec_requires_a_corresponding_adapter() -> Result<()> {
    let node = json!({"body":{"fields":[{"attrs":["#[serde(with = \"legacy_wire\")]"]}]}});
    let error = serde_model::check_hooks("models::Stored", &node)
        .err()
        .ok_or_else(|| err("expected an unknown codec error"))?;
    assert!(
        error
            .to_string()
            .contains("legacy_wire requires an explicit wire adapter")
    );
    Ok(())
}
