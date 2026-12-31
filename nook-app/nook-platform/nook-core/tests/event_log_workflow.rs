//! Event-sourcing integration scenarios using the in-memory harness.

use nook_core::EventPublicationDestination;
use nook_core::LocalEventBytes;
use nook_core::{
    AppId, LocalEventStore, ObservedHeads, SigningIdentity, SymmetricKey, VaultCrypto, VaultError,
    VaultEventSession, VaultKeys,
};

use std::slice;

#[path = "event_log_harness.rs"]
mod harness;

use harness::{
    EventLogDevice, ProviderBuckets, approve_join, live_secret_ids, missing_provider_bucket,
    pull_provider_into_device, push_device_outbox, request_join, union_device_from_providers,
};
use nook_core::{
    AppendEventInput, EncryptedSecretPayload, EventError, EventId, IsoTimestamp, OpaqueCiphertext,
    SecretFingerprint, SecretId, SecretType, SecretValue, SecureNoteSecret, StoreId,
    VaultOperation, VaultResult, VaultSecurityEpochRotationInput,
};
use nook_event_log::{EventQuarantineReason, VaultRejection};
use std::collections::{BTreeSet, HashMap};

const TS: &str = "2026-06-28T00:00:00Z";

impl EventLogDevice {
    fn grant_for_rotation(self, member: &nook_core::AppKey) -> VaultResult<Self> {
        let (signing, _) = SigningIdentity::generate()?;
        let public_key = member.public_key();
        let approval = VaultOperation::JoinApproved {
            device_id: member.app_id().clone(),
            signing_public_key: signing.public_key(),
            label: nook_core::MemberLabel::from("Peer".to_owned()),
            secrets_key_ciphertext: self.secrets_key.seal_for(&public_key)?,
            members_key_ciphertext: self.members_key.seal_for(&public_key)?,
            encryption_public_key: public_key,
        };
        Ok(self.append_signed(vec![approval])?.device)
    }

    fn expect_quarantine_unchanged(
        &self,
        result: VaultResult<()>,
        expected_id: &EventId,
        before: &VaultEventSession,
    ) -> anyhow::Result<()> {
        match result {
            Err(VaultError::Event(EventError::LocalAppendQuarantined { event_id, reason })) => {
                assert_eq!(&event_id, expected_id);
                assert_eq!(
                    reason,
                    EventQuarantineReason::Policy(VaultRejection::UnauthorizedActor(
                        self.actor_id()?
                    ))
                );
            }
            _ => anyhow::bail!("expected typed local quarantine rejection"),
        }
        assert_eq!(self.session.heads, before.heads);
        assert_eq!(self.session.key_epoch, before.key_epoch);
        assert_eq!(self.session.store.event_ids(), before.store.event_ids());
        for id in before.store.event_ids() {
            assert_eq!(
                self.session.store.get_bytes(&id),
                before.store.get_bytes(&id)
            );
        }
        assert_eq!(
            self.session.store.pending_outbox("github"),
            before.store.pending_outbox("github")
        );
        assert!(matches!(
            self.session.store.get_bytes(expected_id),
            LocalEventBytes::UnknownEvent
        ));
        Ok(())
    }
}

#[test]
fn unauthorized_append_and_rotation_do_not_publish() -> anyhow::Result<()> {
    let mut device = EventLogDevice::genesis("owner")?;
    let (signing, _) = SigningIdentity::generate()?;
    device.session.signing = signing;
    let before = device.session.clone();
    let revoked = AppId::parse("abcd1234ef567890")?;
    let trigger = VaultOperation::DeviceRevoked {
        device_id: revoked.clone(),
    };
    let store_id = StoreId::parse(device.store_id())?;
    let (event, _) = nook_core::AppendEventInput::build(AppendEventInput {
        store_id: &store_id,
        actor_id: &device.actor_id()?,
        signing_identity: &device.session.signing,
        parents: ObservedHeads::parse(&device.session.heads)?.as_parents(),
        key_epoch: &EventId::parse(&device.session.key_epoch)?,
        created_at: &IsoTimestamp::parse(TS)?,
        operations: vec![trigger.clone()],
    })?;
    let expected_id = event.validate_envelope(&store_id)?;
    let result = match device
        .session
        .append_operations(nook_core::VaultEventAppend {
            operations: vec![trigger],
            created_at: TS,
            destination: EventPublicationDestination::Provider("github"),
        }) {
        Ok(outcome) => {
            device.session = outcome.session;
            Ok(outcome.event_id)
        }
        Err(rejected) => {
            device.session = rejected.session;
            Err(rejected.cause)
        }
    };
    device.expect_quarantine_unchanged(result.map(|_| ()), &expected_id, &before)?;

    let new_keys = VaultKeys::generate()?;
    let old_keys = VaultKeys::from(&device);
    let result = match device
        .session
        .rotate_security_epoch(VaultSecurityEpochRotationInput {
            vault_name: &nook_core::ProjectedVaultName::Unnamed,
            revoked,
            new_keys: &new_keys,
            user_records: &[],
            old_keys: &old_keys,
            created_at: TS,
            destination: EventPublicationDestination::Provider("github"),
        }) {
        Ok(outcome) => {
            device.session = outcome.session;
            Ok(outcome.keys)
        }
        Err(rejected) => {
            device.session = rejected.session;
            Err(rejected.cause)
        }
    };
    device.expect_quarantine_unchanged(result.map(|_| ()), &expected_id, &before)?;
    Ok(())
}

impl From<&EventLogDevice> for VaultKeys {
    fn from(device: &EventLogDevice) -> Self {
        Self {
            secrets_key: device.secrets_key.clone(),
            members_key: device.members_key.clone(),
        }
    }
}

struct RotationFixture {
    old_keys: VaultKeys,
    revoked: AppId,
}

impl TryFrom<&EventLogDevice> for RotationFixture {
    type Error = VaultError;

    fn try_from(device: &EventLogDevice) -> VaultResult<Self> {
        Ok(Self {
            old_keys: VaultKeys::from(device),
            revoked: AppId::parse("abcd1234ef567890")?,
        })
    }
}

impl RotationFixture {
    fn request<'a>(&'a self, new_keys: &'a VaultKeys) -> VaultSecurityEpochRotationInput<'a> {
        VaultSecurityEpochRotationInput {
            vault_name: &nook_core::ProjectedVaultName::Unnamed,
            revoked: self.revoked.clone(),
            new_keys,
            user_records: &[],
            old_keys: &self.old_keys,
            created_at: TS,
            destination: EventPublicationDestination::Provider("github"),
        }
    }

    fn assert_rejected(
        &self,
        before: &VaultEventSession,
        secrets_key: &SymmetricKey,
        members_key: &SymmetricKey,
    ) {
        let replacement = VaultKeys {
            secrets_key: secrets_key.clone(),
            members_key: members_key.clone(),
        };
        let Err(rejection) = before
            .clone()
            .rotate_security_epoch(self.request(&replacement))
        else {
            panic!("rotation must reject reused key material");
        };
        assert!(matches!(
            rejection.cause,
            VaultError::Validation(nook_core::ValidationError::SymmetricKeyInvalid)
        ));
        assert_eq!(rejection.session.key_epoch, before.key_epoch);
        assert_eq!(rejection.session.heads, before.heads);
        assert_eq!(
            rejection.session.store.event_ids(),
            before.store.event_ids()
        );
        assert_eq!(
            rejection.session.store.pending_outbox("github"),
            before.store.pending_outbox("github")
        );
    }
}

#[test]
fn rotations_reject_reused_keys_before_publication() -> VaultResult<()> {
    let device = EventLogDevice::genesis("owner")?;
    let rotation = RotationFixture::try_from(&device)?;
    let retiring = &rotation.old_keys;
    let fresh = VaultKeys::generate()?;
    rotation.assert_rejected(&device.session, &retiring.secrets_key, &fresh.members_key);
    rotation.assert_rejected(&device.session, &fresh.secrets_key, &retiring.secrets_key);
    rotation.assert_rejected(&device.session, &retiring.members_key, &fresh.members_key);
    rotation.assert_rejected(&device.session, &fresh.secrets_key, &retiring.members_key);
    rotation.assert_rejected(&device.session, &fresh.secrets_key, &fresh.secrets_key);
    Ok(())
}

#[test]
fn rotation_grants_both_new_keys_only_to_surviving_members() -> VaultResult<()> {
    let survivor = nook_core::AppKey::generate()?;
    let revoked = nook_core::AppKey::generate()?;
    let device = EventLogDevice::genesis("owner")?
        .grant_for_rotation(&survivor)?
        .grant_for_rotation(&revoked)?;
    let rotation = RotationFixture {
        old_keys: VaultKeys::from(&device),
        revoked: revoked.app_id().clone(),
    };
    let fresh = VaultKeys::generate()?;
    let rotated = device
        .session
        .rotate_security_epoch(rotation.request(&fresh))
        .map_err(nook_core::VaultEventSessionRejection::into_cause)?;
    let graph = rotated
        .session
        .store
        .load_graph(&rotated.session.store_id)?;
    // Inspect the signed rows themselves. A later projection could hide
    // an envelope still decryptable by the revoked device.
    let Some(records) = graph
        .applicable_events()
        .into_iter()
        .flat_map(|event| &event.body.operations)
        .find_map(|operation| match operation {
            VaultOperation::EpochCheckpoint {
                rotated_meta_records,
                ..
            } => Some(rotated_meta_records.records()),
            _ => None,
        })
    else {
        panic!("authorized rotation must publish its grant checkpoint");
    };
    let view = nook_core::VaultRecordView::new(records);
    assert_eq!(view.secrets_key(&survivor)?, fresh.secrets_key);
    assert_eq!(view.members_key(&survivor)?, fresh.members_key);
    assert!(matches!(
        view.auth_envelopes(&revoked),
        Err(nook_core::MultiDeviceError::AuthEnvelopeNotFound { .. })
    ));
    Ok(())
}

#[test]
fn authenticated_rotation_retry_reuses_both_signed_events() -> VaultResult<()> {
    let device = EventLogDevice::genesis("owner")?;
    let rotation = RotationFixture::try_from(&device)?;
    let fresh = VaultKeys::generate()?;
    let mut retry = device.session.clone();
    let first = device
        .session
        .rotate_security_epoch(rotation.request(&fresh))
        .map_err(nook_core::VaultEventSessionRejection::into_cause)?
        .session;
    // A genuine signature under a different event address cannot satisfy the retry.
    let heads = first.store.load_graph(&first.store_id)?.heads();
    let [checkpoint] = heads.as_slice() else {
        panic!("expected one checkpoint");
    };
    let earlier = retry.store.pending_outbox("github");
    let [(_, genesis)] = earlier.as_slice() else {
        panic!("expected one import");
    };
    retry.store = retry.store.put_event(nook_core::LocalEventWrite {
        event_id: checkpoint.clone(),
        bytes: genesis.clone(),
    });
    let Err(rejected) = retry
        .clone()
        .rotate_security_epoch(rotation.request(&fresh))
    else {
        panic!("rotation must reject a misaddressed checkpoint");
    };
    assert!(matches!(
        rejected.cause,
        VaultError::Event(EventError::ParseStoredEvent(_))
    ));
    assert_eq!(rejected.session.store.pending_outbox("github"), earlier);
    assert_eq!(rejected.session.key_epoch, retry.key_epoch);
    assert_eq!(rejected.session.heads, retry.heads);

    // Both events are present and authorized, but the local heads are stale.
    retry.store.clone_from(&first.store);
    let replayed = retry
        .rotate_security_epoch(rotation.request(&fresh))
        .map_err(nook_core::VaultEventSessionRejection::into_cause)?
        .session;
    assert_eq!(first.store.event_ids().len(), 3);
    assert_eq!(replayed.store.event_ids(), first.store.event_ids());
    assert_eq!(
        replayed.store.pending_outbox("github"),
        first.store.pending_outbox("github")
    );
    assert_eq!(replayed.heads, first.heads);
    assert_eq!(replayed.key_epoch, first.key_epoch);
    Ok(())
}

#[test]
fn applied_pending_and_duplicate_appends_keep_publication_behavior() -> VaultResult<()> {
    let mut applied = EventLogDevice::genesis("owner")?;
    let genesis_heads = applied.session.heads.clone();
    let epoch = applied.session.key_epoch.clone();
    let mut pending = EventLogDevice::replica_of(&applied)?;
    pending.session.heads = genesis_heads.clone();
    let operation = VaultOperation::SecretDeleted {
        secret_id: SecretId::from_vault_record("secret_absent00010"),
    };
    let outcome = applied.append_signed(vec![operation.clone()])?;
    applied = outcome.device;
    let event_id = outcome.event_id;
    assert_eq!(applied.session.heads, vec![event_id.as_str().to_owned()]);
    assert_eq!(applied.session.key_epoch, epoch);
    let graph = applied.session.store.load_graph(applied.store_id())?;
    assert_eq!(graph.applicable_events().len(), 2);
    assert!(graph.pending_events().is_empty());
    let outcome = pending.append_signed(vec![operation.clone()])?;
    pending = outcome.device;
    let pending_id = outcome.event_id;
    assert_eq!(pending_id, event_id);
    assert_eq!(pending.session.heads, applied.session.heads);
    assert_eq!(pending.session.key_epoch, epoch);
    assert_eq!(
        pending.session.store.get_bytes(&event_id),
        applied.session.store.get_bytes(&event_id)
    );
    assert_eq!(
        pending
            .session
            .store
            .load_graph(pending.store_id())?
            .pending_events()
            .len(),
        1
    );
    let pending_outbox = pending.session.store.pending_outbox("github");
    assert_eq!(pending_outbox.len(), 1);
    let pending_event = pending_outbox
        .first()
        .unwrap_or_else(|| panic!("pending outbox event must exist"));
    assert_eq!(pending_event.0, event_id);
    assert_eq!(
        LocalEventBytes::Stored(pending_event.1.clone()),
        applied.session.store.get_bytes(&event_id)
    );

    let new_keys = VaultKeys::generate()?;
    let rotation = RotationFixture::try_from(&pending)?;
    let Err(unresolved) = pending
        .session
        .rotate_security_epoch(rotation.request(&new_keys))
    else {
        panic!("rotation must wait for the missing ancestor");
    };
    assert!(matches!(
        unresolved.cause,
        VaultError::Event(EventError::IncompleteEventManifest)
    ));
    pending.session = unresolved.session;
    assert_eq!(pending.session.key_epoch, epoch);
    assert_eq!(pending.session.store.event_ids(), vec![pending_id]);
    assert_eq!(
        pending.session.store.pending_outbox("github"),
        pending_outbox
    );

    let before_events = applied.remote_events();
    let before_outbox = applied.session.store.pending_outbox("github");
    assert!(before_outbox.contains(pending_event));
    applied.session.heads = genesis_heads;
    let duplicate = applied.append_signed(vec![operation])?;
    applied = duplicate.device;
    assert_eq!(duplicate.event_id, event_id);
    assert_eq!(applied.session.heads, pending.session.heads);
    assert_eq!(applied.session.key_epoch, epoch);
    assert_eq!(applied.remote_events(), before_events);
    assert_eq!(
        applied.session.store.pending_outbox("github"),
        before_outbox
    );
    Ok(())
}

fn test_fingerprint(label: &str) -> SecretFingerprint {
    SecretFingerprint::from_trusted(format!("test:{label}"))
}

fn event_id_set(device: &EventLogDevice) -> BTreeSet<String> {
    device
        .session
        .store
        .event_ids()
        .into_iter()
        .map(|id| id.as_str().to_owned())
        .collect()
}

fn provider_event_id_set(provider: &nook_core::LocalEventStore) -> BTreeSet<String> {
    provider
        .event_ids()
        .into_iter()
        .map(|id| id.as_str().to_owned())
        .collect()
}

fn expect_provider_event_sets_equal(
    providers: &ProviderBuckets,
    names: &[&str],
) -> VaultResult<()> {
    let mut iter = names.iter();
    let first_name = iter
        .next()
        .ok_or_else(|| missing_provider_bucket("provider-set"))?;
    let first = provider_event_id_set(
        providers
            .get(*first_name)
            .ok_or_else(|| missing_provider_bucket(first_name))?,
    );
    for name in iter {
        let current = provider_event_id_set(
            providers
                .get(*name)
                .ok_or_else(|| missing_provider_bucket(name))?,
        );
        assert_eq!(current, first, "{name} did not contain the same event set");
    }
    Ok(())
}

struct SecureNoteFixture<'a> {
    secret_id: &'a str,
    title: &'a str,
    note: &'a str,
}

impl SecureNoteFixture<'_> {
    fn append_to(self, device: EventLogDevice) -> VaultResult<EventLogDevice> {
        let Self {
            secret_id,
            title,
            note,
        } = self;
        let value = SecretValue::SecureNote(SecureNoteSecret {
            title: title.to_owned(),
            note: note.to_owned(),
        });
        let identity_fingerprint = value.identity_fingerprint(&device.secrets_key)?;
        let fingerprint = value.fingerprint(&device.secrets_key)?;
        let ciphertext = device.crypto.encrypt_value(value.to_yaml()?.as_str())?;
        let operation = VaultOperation::SecretCreated {
            secret: EncryptedSecretPayload::from_armored(
                &SecretId::from_vault_record(secret_id),
                SecretType::SecureNote,
                ciphertext.as_str(),
                identity_fingerprint,
                fingerprint,
            ),
        };
        Ok(device.append_signed(vec![operation])?.device)
    }
}

fn child_event_with_genesis(
    device: &EventLogDevice,
    secret_id: &str,
    ciphertext: &str,
) -> VaultResult<(EventId, Vec<u8>, EventId, Vec<u8>)> {
    let genesis_head = EventId::parse(
        device
            .session
            .heads
            .first()
            .unwrap_or_else(|| panic!("genesis head must exist")),
    )?;
    let genesis_bytes = match device.session.store.get_bytes(&genesis_head) {
        LocalEventBytes::Stored(bytes) => bytes.into(),
        LocalEventBytes::UnknownEvent => return Err(EventError::MissingGenesisBytes.into()),
    };
    let store_id = StoreId::parse(device.store_id())?;
    let actor_id = device.actor_id()?;
    let key_epoch = EventId::parse(&device.session.key_epoch)?;
    let created_at = IsoTimestamp::from_trusted(TS.to_owned());
    let (event, child_bytes) = AppendEventInput::build(AppendEventInput {
        store_id: &store_id,
        actor_id: &actor_id,
        signing_identity: &device.session.signing,
        parents: vec![genesis_head.clone()],
        key_epoch: &key_epoch,
        created_at: &created_at,
        operations: vec![VaultOperation::SecretCreated {
            secret: EncryptedSecretPayload {
                id: SecretId::from_vault_record(secret_id),
                secret_type: SecretType::ApiKey,
                ciphertext: OpaqueCiphertext::from_trusted(ciphertext.to_owned()),
                identity_fingerprint: test_fingerprint("child-identity"),
                fingerprint: test_fingerprint("child-version"),
            },
        }],
    })?;
    Ok((genesis_head, genesis_bytes, event.id()?, child_bytes.into()))
}

#[test]
fn two_device_genesis_append_and_union() -> VaultResult<()> {
    let mut a = EventLogDevice::genesis("a")?;
    let mut b = EventLogDevice::replica_of(&a)?;
    a = a.append_secret("secret_deviceaaaa0", "value-a")?.device;
    b = b.union_from(&a)?;

    let graph_a = a.session.store.load_graph(a.store_id())?;
    let graph_b = b.session.store.load_graph(b.store_id())?;
    assert_eq!(a.project()?.live_secrets(&graph_a).len(), 1);
    assert_eq!(b.project()?.live_secrets(&graph_b).len(), 1);
    Ok(())
}

#[test]
fn file_provider_style_backups_replicate_secure_note_events() -> VaultResult<()> {
    let mut device1 = EventLogDevice::genesis("device 1")?;
    let mut providers: ProviderBuckets = HashMap::from([
        ("common-vault".to_owned(), LocalEventStore::new()),
        ("common-vault-backup".to_owned(), LocalEventStore::new()),
        ("vault2-backup".to_owned(), LocalEventStore::new()),
    ]);

    // Device 1 creates the primary file-sync target and its local-file backup.
    providers = device1.events_for("common-vault").write_to(providers)?;
    providers = device1
        .events_for("common-vault-backup")
        .write_to(providers)?;
    expect_provider_event_sets_equal(&providers, &["common-vault", "common-vault-backup"])?;

    // Device 2 onboards through the shared vault, then device 1 approves that request.
    let mut device2 = EventLogDevice::replica_of(&device1)?;
    device2 = pull_provider_into_device(device2, &providers, "common-vault")?;
    let device2_identity = device2.identity.clone();
    let outcome = request_join(device2, &device2_identity, "device 2")?;
    device2 = outcome.device;
    let join = outcome.join;
    providers = device2.events_for("common-vault").write_to(providers)?;
    device1 = pull_provider_into_device(device1, &providers, "common-vault")?;
    device1 = approve_join(device1, &join, "device 2")?;
    providers = device1.events_for("common-vault").write_to(providers)?;
    device2 = pull_provider_into_device(device2, &providers, "common-vault")?;

    // Device 2 creates its own backup from the same replicated event graph.
    providers = device2.events_for("vault2-backup").write_to(providers)?;

    // A secure note saved on device 1 fans out to its primary and backup targets,
    // then device 2 pulls it from the shared vault and fans out to its backup.
    device1 = SecureNoteFixture {
        secret_id: "secret_replicaten0",
        title: "Replication proof",
        note: "created on device 1",
    }
    .append_to(device1)?;
    providers = device1.events_for("common-vault").write_to(providers)?;
    providers = device1
        .events_for("common-vault-backup")
        .write_to(providers)?;
    device2 = pull_provider_into_device(device2, &providers, "common-vault")?;
    providers = device2.events_for("vault2-backup").write_to(providers)?;

    expect_provider_event_sets_equal(
        &providers,
        &["common-vault", "common-vault-backup", "vault2-backup"],
    )?;
    let common_vault_events = providers
        .get("common-vault")
        .ok_or_else(|| missing_provider_bucket("common-vault"))?
        .event_ids();
    assert_eq!(
        common_vault_events.len(),
        4,
        "genesis + join request + join approval + secure note"
    );
    assert!(
        live_secret_ids(&device2)?.contains("secret_replicaten0"),
        "device 2 did not materialize the secure note after pulling the shared vault"
    );
    Ok(())
}

#[test]
fn concurrent_adds_both_survive_after_union() -> VaultResult<()> {
    let mut a = EventLogDevice::genesis("a")?;
    let mut b = EventLogDevice::replica_of(&a)?;
    b = b.union_from(&a)?;

    a = a.append_secret("secret_concurrenta", "a")?.device;
    b = b.append_secret("secret_concurrentb", "b")?.device;

    a = a.union_from(&b)?;
    b.union_from(&a)?;

    let graph = a.session.store.load_graph(a.store_id())?;
    let projection = a.project()?;
    assert_eq!(projection.live_secrets(&graph).len(), 2);
    assert_eq!(graph.heads().len(), 2);
    Ok(())
}

#[test]
fn event_union_is_associative_commutative_and_idempotent_across_orders() -> VaultResult<()> {
    let root = EventLogDevice::genesis("root")?;
    let mut a = EventLogDevice::replica_of(&root)?;
    let mut b = EventLogDevice::replica_of(&root)?;
    let mut c = EventLogDevice::replica_of(&root)?;
    a = a.union_from(&root)?;
    b = b.union_from(&root)?;
    c = c.union_from(&root)?;

    let shared_head = root
        .session
        .heads
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("genesis head must exist"));
    a.session.heads = vec![shared_head.clone()];
    a = a.append_secret("secret_unionaaaa00", "from-a")?.device;
    b.session.heads = vec![shared_head.clone()];
    b = b.append_secret("secret_unionbbbb00", "from-b")?.device;
    c.session.heads = vec![shared_head];
    c = c.append_secret("secret_unioncccc00", "from-c")?.device;

    let mut ab = a.remote_events();
    ab.extend(b.remote_events());
    let c_events = c.remote_events();

    let mut left_grouped = EventLogDevice::replica_of(&root)?;
    left_grouped = left_grouped.union_from(&root)?;
    left_grouped.session = left_grouped
        .session
        .union_remote(&ab)
        .map_err(|rejected| rejected.cause)?;
    left_grouped.session = left_grouped
        .session
        .union_remote(&c_events)
        .map_err(|rejected| rejected.cause)?;
    // Duplicate delivery is allowed and must not change the materialized view.
    left_grouped.session = left_grouped
        .session
        .union_remote(&ab)
        .map_err(|rejected| rejected.cause)?;

    let mut cb = c.remote_events();
    cb.extend(b.remote_events());
    let a_events = a.remote_events();

    let mut right_grouped = EventLogDevice::replica_of(&root)?;
    right_grouped = right_grouped.union_from(&root)?;
    right_grouped.session = right_grouped
        .session
        .union_remote(&cb)
        .map_err(|rejected| rejected.cause)?;
    right_grouped.session = right_grouped
        .session
        .union_remote(&a_events)
        .map_err(|rejected| rejected.cause)?;

    assert_eq!(event_id_set(&left_grouped), event_id_set(&right_grouped));
    assert_eq!(
        live_secret_ids(&left_grouped)?,
        live_secret_ids(&right_grouped)?
    );
    assert_eq!(live_secret_ids(&left_grouped)?.len(), 3);
    let graph = left_grouped
        .session
        .store
        .load_graph(left_grouped.store_id())?;
    assert_eq!(graph.heads().len(), 3);
    Ok(())
}

#[test]
fn provider_delivery_order_does_not_change_event_set_or_projection() -> VaultResult<()> {
    let root = EventLogDevice::genesis("root")?;
    let mut laptop = EventLogDevice::replica_of(&root)?;
    let mut phone = EventLogDevice::replica_of(&root)?;
    let mut tablet = EventLogDevice::replica_of(&root)?;
    laptop = laptop.union_from(&root)?;
    phone = phone.union_from(&root)?;
    tablet = tablet.union_from(&root)?;

    let shared_head = root
        .session
        .heads
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("genesis head must exist"));
    laptop.session.heads = vec![shared_head.clone()];
    laptop = laptop.append_secret("secret_provideraa0", "github")?.device;
    phone.session.heads = vec![shared_head.clone()];
    phone = phone.append_secret("secret_providerbb0", "drive")?.device;
    tablet.session.heads = vec![shared_head];
    tablet = tablet.append_secret("secret_providercc0", "icloud")?.device;

    let provider_a = laptop.remote_events();
    let provider_b = phone.remote_events();
    let provider_c = tablet.remote_events();

    let mut github_drive_icloud = EventLogDevice::replica_of(&root)?;
    github_drive_icloud.session = github_drive_icloud
        .session
        .union_remote(&provider_a)
        .map_err(|rejected| rejected.cause)?;
    github_drive_icloud.session = github_drive_icloud
        .session
        .union_remote(&provider_b)
        .map_err(|rejected| rejected.cause)?;
    github_drive_icloud.session = github_drive_icloud
        .session
        .union_remote(&provider_c)
        .map_err(|rejected| rejected.cause)?;

    let mut icloud_drive_github = EventLogDevice::replica_of(&root)?;
    icloud_drive_github.session = icloud_drive_github
        .session
        .union_remote(&provider_c)
        .map_err(|rejected| rejected.cause)?;
    icloud_drive_github.session = icloud_drive_github
        .session
        .union_remote(&provider_b)
        .map_err(|rejected| rejected.cause)?;
    icloud_drive_github.session = icloud_drive_github
        .session
        .union_remote(&provider_a)
        .map_err(|rejected| rejected.cause)?;

    assert_eq!(
        event_id_set(&github_drive_icloud),
        event_id_set(&icloud_drive_github)
    );
    assert_eq!(
        live_secret_ids(&github_drive_icloud)?,
        live_secret_ids(&icloud_drive_github)?
    );
    Ok(())
}

#[path = "event_log_workflow/convergence.rs"]
mod convergence;
