use std::error::Error as StdError;

use super::*;
use serde_json::json;
use tempfile::TempDir;

type Test = Result<(), Box<dyn StdError>>;

fn record(id: &str, versions: &[&str], variants: &[&str]) -> TypeRecord {
    let mut changes = Vec::new();
    let mut prior = None;
    for &version in versions {
        changes.push(json!({
            "operation": if prior.is_none() { "baseline" } else { "changed" },
            "version": version, "previousVersion": prior, "summary": format!("Shape at {version}"),
            "details": []
        }));
        prior = Some(version);
    }
    serde_json::from_value(json!({
        "id": id, "typeKind": "enum", "rustType": format!("model::{id}"), "formats":["vault"],
        "version": prior, "wire": {"variants": variants}, "changes": changes
    }))
    .expect("valid fixture")
}

fn registry(types: Vec<TypeRecord>) -> Registry {
    Registry {
        manifest_version: 1,
        types,
    }
}

fn initial(types: Vec<TypeRecord>) -> Snapshot {
    merge(registry(types), Anchor::Source, None, None).expect("valid baseline fixture")
}

fn compare(
    types: Vec<TypeRecord>,
    previous: &Snapshot,
    existing: Option<&Snapshot>,
) -> Result<Snapshot, Error> {
    merge(registry(types), Anchor::Source, Some(previous), existing)
}

#[test]
fn all_registered_models_emitted_in_id_order_and_only_changed_history_grows() -> Test {
    let mut alpha = record("a", &["1.0.0"], &["Read", "Write"]);
    alpha.type_kind = TypeKind::Struct;
    alpha.wire = json!({"fields":["name"]});
    let beta = record("b", &["1.0.0"], &["One"]);
    let base = initial(vec![beta.clone(), alpha.clone()]);
    assert_eq!(base.objects[0].id, "a");
    assert_eq!(base, initial(vec![alpha.clone(), beta.clone()]));
    let next_beta = record(
        "b",
        &["1.0.0", "2.7.0-beta.2"],
        &["One", "ArbitraryNewVariant"],
    );
    let updated = compare(vec![next_beta.clone(), alpha.clone()], &base, Some(&base))?;
    assert_eq!(updated.objects[0], base.objects[0]);
    assert_eq!(updated.objects[1].history.len(), 2);
    assert_eq!(updated.objects[1].history[0], base.objects[1].history[0]);
    assert_eq!(
        updated,
        compare(vec![alpha.clone(), next_beta], &base, Some(&updated))?
    );
    let mut changed_same_version = beta;
    changed_same_version.wire = json!({"variants":["RemovedOrRenamed"]});
    assert!(compare(vec![alpha, changed_same_version], &base, Some(&base)).is_err());
    Ok(())
}

#[test]
fn arbitrary_persisted_shape_changes_cannot_reuse_a_version() {
    let original = record("event", &["1.2.0"], &["Pin"]);
    let base = initial(vec![original.clone()]);
    for altered in [
        json!({"variants":["Pin","Passkey"]}),
        json!({"variants":[]}),
        json!({"variants":["Credential"]}),
        json!({"tag":"kind","variants":["Pin"]}),
        json!({"variants":[{"Pin":{"wrapped":"bytes"}}]}),
    ] {
        let mut next = original.clone();
        next.wire = altered;
        assert!(compare(vec![next], &base, Some(&base)).is_err());
    }
}

#[test]
fn rejects_missing_reused_downgraded_versions_and_nonmonotonic_semver() {
    let original = record("id", &["2.0.0-rc.2"], &["A"]);
    let base = initial(vec![original.clone()]);
    for invalid_version in ["1.99.99", "2.0.0-rc.1", "2.0.0-rc.2+build"] {
        let invalid = record("id", &["2.0.0-rc.2", invalid_version], &["B"]);
        assert!(compare(vec![invalid], &base, Some(&base)).is_err());
    }
    let stable = record("id", &["2.0.0-rc.2", "2.0.0"], &["A", "B"]);
    assert!(compare(vec![stable.clone()], &base, Some(&base)).is_ok());
    let mut missing = stable.clone();
    missing.changes[1].previous_version = None;
    assert!(compare(vec![missing], &base, Some(&base)).is_err());
    let mut mismatched = stable;
    mismatched.version = semver::Version::new(2, 1, 0);
    assert!(compare(vec![mismatched], &base, Some(&base)).is_err());
    assert!(compare(vec![], &base, Some(&base)).is_err());
    assert!(compare(vec![original.clone(), original], &base, Some(&base)).is_err());
}

#[test]
fn preserves_unbounded_history_and_requires_attested_intermediate_shapes() -> Test {
    let mut declaration = record("id", &["1.0.0"], &["A"]);
    let base = initial(vec![declaration.clone()]);
    let mut proposed = base.clone();
    for major in 2..=6 {
        let previous_digest = proposed.objects[0]
            .history
            .last()
            .unwrap()
            .descriptor_sha256
            .clone();
        let old = declaration.changes.last().unwrap().version.clone();
        let new = semver::Version::new(major, 0, 0);
        declaration.version = new.clone();
        let change = serde_json::from_value(json!({
            "version":new, "previousVersion":old,"operation":"changed","summary":format!("Change {major}"),
            "previousDescriptorSha256":previous_digest, "details":[]
        }))?;
        declaration.changes.push(change);
        declaration.wire = json!({"fields": [format!("field{major}")]});
        proposed = compare(vec![declaration.clone()], &base, Some(&proposed))?;
    }
    assert_eq!(proposed.objects[0].history.len(), 6);
    assert_eq!(
        proposed,
        compare(vec![declaration.clone()], &base, Some(&proposed))?
    );
    assert!(compare(vec![declaration.clone()], &base, Some(&base)).is_err());
    let mut fabricated = proposed;
    let intermediate = &mut fabricated.objects[0].history[2];
    intermediate.wire = json!({"fields":["not-the-stored-shape"]});
    intermediate.descriptor_sha256 = intermediate.digest("id")?;
    assert!(compare(vec![declaration], &base, Some(&fabricated)).is_err());
    Ok(())
}

#[test]
fn public_release_checks_reviewed_intermediate_commits_without_a_second_source_binding() -> Test {
    let base = initial(vec![record("id", &["1.0.0"], &["A"])]);
    let second = record("id", &["1.0.0", "2.0.0"], &["A", "B"]);
    let reviewed = compare(vec![second], &base, Some(&base))?;
    let third = record("id", &["1.0.0", "2.0.0", "3.0.0"], &["B"]);
    let final_state = compare(vec![third.clone()], &reviewed, Some(&reviewed))?;
    assert!(compare(vec![third.clone()], &base, Some(&final_state)).is_err());
    assert_eq!(
        final_state,
        merge(
            registry(vec![third]),
            Anchor::Released,
            Some(&base),
            Some(&final_state)
        )?
    );
    Ok(())
}

#[test]
fn type_retirements_and_renames_need_permanent_reciprocal_tombstones() -> Test {
    let original = record("old", &["1.0.0"], &["A"]);
    let base = initial(vec![original.clone()]);
    let mut replacement = record("new", &["1.0.0"], &["A"]);
    assert!(compare(vec![original, replacement.clone()], &base, Some(&base)).is_err());
    replacement.changes[0].operation = ChangeOperation::Added;
    replacement.changes[0].renamed_from = Some("old".into());
    assert!(compare(vec![replacement.clone()], &base, Some(&base)).is_err());
    let mut tombstone = record("old", &["1.0.0", "2.0.0"], &[]);
    tombstone.changes[1].operation = ChangeOperation::Retired;
    tombstone.changes[1].renamed_to = Some("new".into());
    tombstone.wire = Value::Null;
    let next = compare(
        vec![replacement.clone(), tombstone.clone()],
        &base,
        Some(&base),
    )?;
    assert_eq!(next.objects.len(), 2);
    assert!(compare(vec![replacement.clone()], &next, Some(&next)).is_err());
    tombstone.changes[1].renamed_to = None;
    assert!(compare(vec![replacement, tombstone], &base, Some(&base)).is_err());
    Ok(())
}

#[test]
fn syntax_and_unsupported_manifest_errors_are_distinct_from_initial_bootstrap() -> Test {
    assert!(strict_json::parse(br#"{"wire":{"x":1,"x":2}}"#).is_err());
    let dir = TempDir::new()?;
    let absent = dir.path().join("missing-previous");
    let destination = dir.path().join("history.json");
    let current = record("id", &["1.0.0"], &["A"]);
    assert!(
        synchronize(
            registry(vec![current.clone()]),
            Anchor::Source,
            Some(&absent),
            &destination,
            true
        )
        .is_err()
    );
    assert!(!destination.exists());
    fs::write(&absent, br#"{"schemaVersion":2,"objects":[]}"#)?;
    assert!(
        synchronize(
            registry(vec![current]),
            Anchor::Source,
            Some(&absent),
            &destination,
            true
        )
        .is_err()
    );
    assert!(!destination.exists());
    Ok(())
}

#[test]
fn invalid_update_never_changes_destination_and_repeated_updates_are_byte_identical() -> Test {
    let temp = TempDir::new()?;
    let old_file = temp.path().join("base");
    let destination = temp.path().join("current");
    let current = record("id", &["1.0.0"], &["A"]);
    synchronize(
        registry(vec![current.clone()]),
        Anchor::Source,
        None,
        &old_file,
        true,
    )?;
    let bytes = fs::read(&old_file)?;
    fs::write(&destination, &bytes)?;
    let run = |entry, update| {
        synchronize(
            registry(vec![entry]),
            Anchor::Source,
            Some(&old_file),
            &destination,
            update,
        )
    };
    let mut changed_without_bump = current.clone();
    changed_without_bump.wire = json!({"renamed":true});
    for update in [false, true] {
        assert!(run(changed_without_bump.clone(), update).is_err());
        assert_eq!(fs::read(&destination)?, bytes);
    }
    let valid = record("id", &["1.0.0", "1.1.0"], &["A", "B"]);
    assert!(run(valid.clone(), false).is_err());
    run(valid.clone(), true)?;
    let updated_bytes = fs::read(&destination)?;
    run(valid.clone(), false)?;
    run(valid.clone(), true)?;
    assert_eq!(fs::read(&destination)?, updated_bytes);
    let mut corrupt = Snapshot::parse(&updated_bytes, &destination)?;
    let old = &mut corrupt.objects[0].history[0];
    old.wire = json!({"rewritten":"prior"});
    old.descriptor_sha256 = old.digest("id")?;
    let malformed = corrupt.canonical_bytes()?;
    fs::write(&destination, &malformed)?;
    assert!(run(valid, true).is_err());
    assert_eq!(fs::read(&destination)?, malformed);
    Ok(())
}

#[test]
fn explicitly_registered_unused_types_are_reported_without_inventing_a_format() -> Test {
    let mut standalone = record("unused-state", &["1.0.0"], &["Unreferenced"]);
    standalone.formats.clear();
    let expected = merge(registry(vec![standalone]), Anchor::Source, None, None)?;
    assert!(expected.objects[0].history[0].formats.is_empty());
    Ok(())
}
