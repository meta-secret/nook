//! File-sync provider replication scenarios for the vault event log.
//!
//! These model the WASM local-folder / file-sync path as content-addressed
//! provider buckets (`vault-a.yaml` style): join, disconnect, concurrent offline
//! edits, and reconnect. Domain sync semantics live here; Node wasm-bindgen
//! tests cannot drive the browser File System Access API.

#[path = "event_log_harness.rs"]
mod harness;

use nook_core::{EventId, LocalEventStore, SecretId, VaultResult};

use harness::{
    EventLogDevice, JoinApplicant, LoginFixture, LoginReplacement, ProviderBuckets, ProviderRead,
    live_secret_ids, missing_provider_bucket,
};

use std::collections::{BTreeSet, HashMap};

const VAULT_A: &str = "vault-a";
const VAULT_A_DEVICE_B: &str = "vault-a-device-b";
const LOGIN_SITE: &str = "https://login-a-1.example.com";
const LOGIN_USER: &str = "alice";

fn provider_event_count(providers: &ProviderBuckets, provider: &str) -> VaultResult<usize> {
    Ok(providers
        .get(provider)
        .ok_or_else(|| missing_provider_bucket(provider))?
        .event_ids()
        .len())
}

/// Device-a creates vault-a, device-b joins through the shared file provider.
fn enrolled_pair_with_file_providers()
-> VaultResult<(EventLogDevice, EventLogDevice, ProviderBuckets)> {
    let mut device_a = EventLogDevice::genesis("device-a")?;
    let mut providers: ProviderBuckets = HashMap::from([
        (VAULT_A.to_owned(), LocalEventStore::new()),
        (VAULT_A_DEVICE_B.to_owned(), LocalEventStore::new()),
    ]);

    providers = device_a.events_for(VAULT_A).write_to(providers)?;

    let mut device_b = EventLogDevice::replica_of(&device_a)?;
    device_b = device_b.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    let device_b_identity = device_b.identity.clone();
    let outcome = device_b.request_join(&JoinApplicant {
        key: &device_b_identity,
        label: "device-b",
    })?;
    device_b = outcome.device;
    let join = outcome.join;
    providers = device_b.events_for(VAULT_A).write_to(providers)?;
    providers = device_b.events_for(VAULT_A_DEVICE_B).write_to(providers)?;

    device_a = device_a.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    device_a = join.approve(device_a)?.device;
    providers = device_a.events_for(VAULT_A).write_to(providers)?;
    device_b = device_b.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    providers = device_b.events_for(VAULT_A_DEVICE_B).write_to(providers)?;

    Ok((device_a, device_b, providers))
}

fn disconnected_pair_with_shared_head()
-> VaultResult<(EventLogDevice, EventLogDevice, ProviderBuckets, EventId)> {
    let (device_a, device_b, mut providers) = enrolled_pair_with_file_providers()?;
    let shared_head = device_a
        .session
        .heads
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("genesis head must exist"));
    *providers
        .get_mut(VAULT_A)
        .ok_or_else(|| missing_provider_bucket(VAULT_A))? = LocalEventStore::new();
    Ok((device_a, device_b, providers, shared_head))
}

#[test]
fn disconnect_then_concurrent_same_identity_logins_both_survive_on_reconnect() -> anyhow::Result<()>
{
    // 1–4. device-a owns vault-a; device-b joins and has its own file-sync target.
    let (mut device_a, mut device_b, mut providers, shared_head) =
        disconnected_pair_with_shared_head()?;

    // 5. The shared vault-a file-sync target is absent (devices are offline from each other).
    assert_eq!(provider_event_count(&providers, VAULT_A)?, 0);

    // 6–7. Concurrent offline creates of the same login identity, different passwords.
    device_a.session.heads = vec![shared_head.clone()];
    let login_a = LoginFixture {
        id: "secret_logina1aaaa",
        website_url: LOGIN_SITE,
        username: LOGIN_USER,
        password: "password-from-device-a",
        notes: "created offline on device-a",
    };
    device_a = login_a.append_to(device_a)?;
    device_b.session.heads = vec![shared_head];
    let login_b = LoginFixture {
        id: "secret_logina1bbbb",
        website_url: LOGIN_SITE,
        username: LOGIN_USER,
        password: "password-from-device-b",
        notes: "created offline on device-b",
    };
    device_b = login_b.append_to(device_b)?;

    // While disconnected, device-b can still write its local backup; vault-a stays empty.
    providers = device_b.events_for(VAULT_A_DEVICE_B).write_to(providers)?;
    assert_eq!(provider_event_count(&providers, VAULT_A)?, 0);

    device_b = device_b.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    assert_eq!(
        live_secret_ids(&device_b)?,
        BTreeSet::from(["secret_logina1bbbb".to_owned()])
    );

    // 8. device-b reconnects by attaching a fresh file-sync provider to vault-a.yaml.
    // Seed vault-a from device-a's offline history, then pull into device-b.
    providers = device_a.events_for(VAULT_A).write_to(providers)?;
    device_b = device_b.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    providers = device_b.events_for(VAULT_A).write_to(providers)?;
    device_a = device_a.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;

    let live_a = live_secret_ids(&device_a)?;
    let live_b = live_secret_ids(&device_b)?;
    assert_eq!(
        live_a.len(),
        2,
        "device-a must keep both concurrent creates"
    );
    assert_eq!(
        live_b, live_a,
        "both devices must converge to the same live set"
    );
    assert!(live_a.contains("secret_logina1aaaa"));
    assert!(live_a.contains("secret_logina1bbbb"));

    for device in [&device_a, &device_b] {
        login_a.assert_on(device)?;
        login_b.assert_on(device)?;
    }

    let identities_a = device_a.live_identity_fingerprints()?;
    let identities_b = device_b.live_identity_fingerprints()?;
    assert_eq!(identities_a.len(), 2);
    assert_eq!(
        identities_a.first(),
        identities_a.get(1),
        "same login identity"
    );
    assert_eq!(identities_b, identities_a);

    let graph = device_a.session.store.load_graph(device_a.store_id())?;
    let projection = device_a.project()?;
    assert!(
        !projection.has_blocking_conflicts(),
        "independent concurrent creates are not replacement conflicts"
    );
    assert!(projection.replacement_conflicts.is_empty());
    assert_eq!(graph.heads().len(), 2);
    Ok(())
}

#[test]
fn reconnect_keeps_identical_password_duplicates_as_separate_records() -> anyhow::Result<()> {
    let (mut device_a, mut device_b, mut providers, shared_head) =
        disconnected_pair_with_shared_head()?;

    device_a.session.heads = vec![shared_head.clone()];
    let login_a = LoginFixture {
        id: "secret_samepwdaaaa",
        website_url: LOGIN_SITE,
        username: LOGIN_USER,
        password: "same-password",
        notes: "device-a",
    };
    device_a = login_a.append_to(device_a)?;
    device_b.session.heads = vec![shared_head];
    let login_b = LoginFixture {
        id: "secret_samepwdbbbb",
        website_url: LOGIN_SITE,
        username: LOGIN_USER,
        password: "same-password",
        notes: "device-b",
    };
    device_b = login_b.append_to(device_b)?;

    providers = device_a.events_for(VAULT_A).write_to(providers)?;
    device_b = device_b.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    providers = device_b.events_for(VAULT_A).write_to(providers)?;
    device_a = device_a.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;

    assert_eq!(live_secret_ids(&device_a)?.len(), 2);
    login_a.assert_on(&device_a)?;
    login_b.assert_on(&device_a)?;
    // Sync does not coalesce by version fingerprint the way import enrich does.
    assert_eq!(device_a.live_identity_fingerprints()?.len(), 2);
    Ok(())
}

#[test]
fn reconnect_after_mixed_offline_edits_converges_without_losing_either_branch() -> anyhow::Result<()>
{
    let (mut device_a, mut device_b, mut providers, shared_head) =
        disconnected_pair_with_shared_head()?;

    device_a.session.heads = vec![shared_head.clone()];
    let login_a = LoginFixture {
        id: "secret_logina1aaaa",
        website_url: LOGIN_SITE,
        username: LOGIN_USER,
        password: "password-from-device-a",
        notes: "",
    };
    device_a = login_a.append_to(device_a)?;
    let extra_a = LoginFixture {
        id: "secret_onlyonaaaaa",
        website_url: "https://only-a.example.com",
        username: "bob",
        password: "only-a-password",
        notes: "",
    };
    device_a = extra_a.append_to(device_a)?;

    device_b.session.heads = vec![shared_head];
    let login_b = LoginFixture {
        id: "secret_logina1bbbb",
        website_url: LOGIN_SITE,
        username: LOGIN_USER,
        password: "password-from-device-b",
        notes: "",
    };
    device_b = login_b.append_to(device_b)?;
    let extra_b = LoginFixture {
        id: "secret_onlyonbbbbb",
        website_url: "https://only-b.example.com",
        username: "carol",
        password: "only-b-password",
        notes: "",
    };
    device_b = extra_b.append_to(device_b)?;

    providers = device_a.events_for(VAULT_A).write_to(providers)?;
    device_b = device_b.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    providers = device_b.events_for(VAULT_A).write_to(providers)?;
    device_a = device_a.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    device_b.events_for(VAULT_A_DEVICE_B).write_to(providers)?;

    let live = live_secret_ids(&device_a)?;
    assert_eq!(live.len(), 4);
    assert_eq!(live_secret_ids(&device_b)?, live);
    for expected in [&login_a, &extra_a, &login_b, &extra_b] {
        expected.assert_on(&device_a)?;
    }
    Ok(())
}

#[test]
fn concurrent_replace_of_shared_secret_surfaces_conflict_group_after_reconnect()
-> anyhow::Result<()> {
    let (mut device_a, mut device_b, mut providers) = enrolled_pair_with_file_providers()?;
    let original = LoginFixture {
        id: "secret_sharedlogin",
        website_url: LOGIN_SITE,
        username: LOGIN_USER,
        password: "shared-password",
        notes: "",
    };
    device_a = original.append_to(device_a)?;
    providers = device_a.events_for(VAULT_A).write_to(providers)?;
    device_b = device_b.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    providers = device_b.events_for(VAULT_A_DEVICE_B).write_to(providers)?;

    let shared_head = device_a
        .session
        .heads
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("genesis head must exist"));
    *providers
        .get_mut(VAULT_A)
        .ok_or_else(|| missing_provider_bucket(VAULT_A))? = LocalEventStore::new();

    device_a.session.heads = vec![shared_head.clone()];
    let replacement_a = LoginFixture {
        id: "secret_replaceaaaa",
        password: "changed-on-a",
        ..original
    };
    device_a = replacement_a.replace_on(LoginReplacement {
        device: device_a,
        original: &original,
    })?;
    device_b.session.heads = vec![shared_head];
    let replacement_b = LoginFixture {
        id: "secret_replacebbbb",
        password: "changed-on-b",
        ..original
    };
    device_b = replacement_b.replace_on(LoginReplacement {
        device: device_b,
        original: &original,
    })?;

    providers = device_a.events_for(VAULT_A).write_to(providers)?;
    device_b = device_b.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    providers = device_b.events_for(VAULT_A).write_to(providers)?;
    device_a = device_a.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;

    let projection = device_a.project()?;
    replacement_a.assert_on(&device_a)?;
    replacement_b.assert_on(&device_a)?;
    assert!(projection.has_blocking_conflicts());
    assert!(
        projection
            .replacement_conflicts
            .contains_key(&SecretId::parse(original.id)?)
    );
    assert_eq!(live_secret_ids(&device_a)?.len(), 2);
    assert_eq!(live_secret_ids(&device_b)?, live_secret_ids(&device_a)?);
    Ok(())
}

#[test]
fn three_way_file_provider_fanout_keeps_concurrent_logins() -> anyhow::Result<()> {
    let (mut device_a, mut device_b, mut providers) = enrolled_pair_with_file_providers()?;
    providers.insert("vault-a-backup".to_owned(), LocalEventStore::new());
    providers = device_a.events_for("vault-a-backup").write_to(providers)?;

    let mut device_c = EventLogDevice::replica_of(&device_a)?;
    device_c = device_c.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    let shared_head = device_a
        .session
        .heads
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("genesis head must exist"));

    device_a.session.heads = vec![shared_head.clone()];
    let login_a = LoginFixture {
        id: "secret_threewayaaa",
        website_url: "https://a.example.com",
        username: "a",
        password: "pw-a",
        notes: "",
    };
    device_a = login_a.append_to(device_a)?;
    device_b.session.heads = vec![shared_head.clone()];
    let login_b = LoginFixture {
        id: "secret_threewaybbb",
        website_url: "https://b.example.com",
        username: "b",
        password: "pw-b",
        notes: "",
    };
    device_b = login_b.append_to(device_b)?;
    device_c.session.heads = vec![shared_head];
    let login_c = LoginFixture {
        id: "secret_threewayccc",
        website_url: "https://c.example.com",
        username: "c",
        password: "pw-c",
        notes: "",
    };
    device_c = login_c.append_to(device_c)?;

    // Each device publishes its offline branch into the shared vault (and backups).
    providers = device_a.events_for(VAULT_A).write_to(providers)?;
    providers = device_a.events_for("vault-a-backup").write_to(providers)?;
    providers = device_b.events_for(VAULT_A).write_to(providers)?;
    providers = device_b.events_for(VAULT_A_DEVICE_B).write_to(providers)?;
    providers = device_c.events_for(VAULT_A).write_to(providers)?;

    device_a = device_a.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    device_b = device_b.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    device_c = device_c.pull_from(&ProviderRead {
        buckets: &providers,
        name: VAULT_A,
    })?;
    providers = device_a.events_for("vault-a-backup").write_to(providers)?;
    providers = device_b.events_for(VAULT_A_DEVICE_B).write_to(providers)?;

    for device in [&device_a, &device_b, &device_c] {
        assert_eq!(live_secret_ids(device)?.len(), 3);
        login_a.assert_on(device)?;
        login_b.assert_on(device)?;
        login_c.assert_on(device)?;
    }
    assert_eq!(
        provider_event_count(&providers, VAULT_A)?,
        provider_event_count(&providers, "vault-a-backup")?
    );
    Ok(())
}
