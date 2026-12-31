//! The browser extension is an app of its keyrings with a key of its own:
//! the web app adds that key to the keyring with every vault's DEK
//! encrypted to it, and the extension completes its join from the keyring's
//! log the approval hands it. It pairs vaults members create later and
//! joins a second keyring with a second app key.
//!
//! This composes the same domain steps `add_keyring_member` (web app) and
//! `join_keyring_from_log` (the extension's offscreen WASM session) run,
//! without a sync provider.

use nook_core::{
    AdoptedKeyringLabel, AppKey, BrowserExtensionInstallation, BrowserExtensionMembership, EventId,
    IsoTimestamp, KeyringConnectionKey, KeyringConnectionKeyRequest, KeyringControlLog,
    KeyringControlOperation, KeyringControlSnapshot, KeyringControlSnapshotRequest,
    KeyringControlStanding, KeyringControlState, KeyringCreation, KeyringDirectory, KeyringEvent,
    KeyringEventInsertStatus, KeyringEventSigning, KeyringExtensionStep, KeyringGenesisRequest,
    KeyringHealth, KeyringHealthAssessment, KeyringHealthStage, KeyringId,
    KeyringInvitationBinding, KeyringJoinCompletion, KeyringJoinCompletionPlan, KeyringMemberAdd,
    KeyringMemberKeys, KeyringNextStep, KeyringProtectionTaskState, KeyringPublicName,
    KeyringVaultKeyOpening, KeyringVaultPairingRequest, KeyringVaultRegistration, LocalKeyringLog,
    MemberLabel, MemberLabelState, MultiDeviceError, OpenedVaultDek, ReplicatedKeyringAdoption,
    ReplicatedKeyringMembership, ReplicatedKeyringStanding, ReplicatedMembershipRequest,
    SigningIdentity, StoreId, VaultError, VaultKeys,
};

fn at() -> IsoTimestamp {
    IsoTimestamp::from_trusted("2026-10-16T12:00:00Z".to_owned())
}

fn epoch(seed: char) -> anyhow::Result<EventId> {
    // 32 digest bytes: the 43rd base64url character carries no stray bits.
    Ok(EventId::parse(&format!(
        "sha256u:{}A",
        seed.to_string().repeat(42)
    ))?)
}

/// One installation's keys: an app key and its keyring event signer.
struct Member {
    app: AppKey,
    signer: SigningIdentity,
}

impl Member {
    fn new() -> anyhow::Result<Self> {
        Ok(Self {
            app: AppKey::generate()?,
            signer: SigningIdentity::generate()?.0,
        })
    }

    /// Whether a keyring log this installation holds lists this key.
    fn local_log(&self, keyrings: &[&WebKeyring]) -> LocalKeyringLog {
        let replicated = keyrings.iter().any(|keyring| {
            keyring
                .state()
                .is_ok_and(|state| state.member(self.app.app_id()).is_some())
        });
        if replicated {
            LocalKeyringLog::Replicated
        } else {
            LocalKeyringLog::Empty
        }
    }

    fn keys(&self, label: &str) -> KeyringMemberKeys {
        KeyringMemberKeys {
            app_id: self.app.app_id().clone(),
            encryption_public_key: self.app.public_key(),
            signing_public_key: self.signer.public_key(),
            label: MemberLabel::from_trusted(label.to_owned()),
        }
    }
}

/// A web-app member that founded a keyring and owns its vaults.
struct WebKeyring {
    keyring_id: KeyringId,
    founder: Member,
    log: KeyringControlLog,
    vaults: Vec<(StoreId, EventId, VaultKeys)>,
}

impl WebKeyring {
    fn found() -> anyhow::Result<Self> {
        let keyring_id = KeyringId::generate()?;
        let founder = Member::new()?;
        let created_at = at();
        let genesis = KeyringEvent::genesis(KeyringGenesisRequest {
            keyring_id: &keyring_id,
            founder: founder.keys("Laptop"),
            signing: KeyringEventSigning {
                signing_key: founder.signer.signing_key(),
                created_at: &created_at,
            },
        })?;
        let log = KeyringControlLog::new(keyring_id.clone())
            .insert(genesis)?
            .log;
        Ok(Self {
            keyring_id,
            founder,
            log,
            vaults: Vec::new(),
        })
    }

    fn append(
        &mut self,
        signer: &Member,
        operation: KeyringControlOperation,
    ) -> anyhow::Result<()> {
        let created_at = at();
        let event = self.log.build_append(
            vec![operation],
            &KeyringEventSigning {
                signing_key: signer.signer.signing_key(),
                created_at: &created_at,
            },
        )?;
        let inserted = self.log.clone().insert(event)?;
        anyhow::ensure!(
            inserted.status == KeyringEventInsertStatus::Applied,
            "keyring event did not apply: {:?}",
            inserted.status
        );
        self.log = inserted.log;
        Ok(())
    }

    fn state(&self) -> anyhow::Result<KeyringControlState> {
        Ok(KeyringControlState::project(&self.log)?)
    }

    /// The keyring as one member installation sees it.
    fn snapshot_for(&self, member: &Member) -> anyhow::Result<KeyringControlSnapshot> {
        Ok(KeyringControlSnapshot::project(
            &KeyringControlSnapshotRequest {
                log: &self.log,
                keyring_label: "Family",
                app_key: &member.app,
                providers: &[],
            },
        )?)
    }

    /// The founder creates a vault; the keyring wraps its key to every
    /// active member.
    fn create_vault(&mut self, seed: char) -> anyhow::Result<StoreId> {
        let store_id = StoreId::generate()?;
        let key_epoch = epoch(seed)?;
        let keys = VaultKeys::generate()?;
        let operation = self
            .state()?
            .vault_registration_operation(KeyringVaultRegistration {
                dek: OpenedVaultDek {
                    store_id: &store_id,
                    key_epoch: &key_epoch,
                    keys: &keys,
                },
            })?;
        let founder = Member {
            app: self.founder.app.clone(),
            signer: self.founder.signer.clone(),
        };
        self.append(&founder, operation)?;
        self.vaults.push((store_id.clone(), key_epoch, keys));
        Ok(store_id)
    }

    /// Approving the extension: the web app adds its key, as the connect
    /// request carried it, with every vault's DEK encrypted to it.
    fn add(&mut self, extension: &Member) -> anyhow::Result<()> {
        let founder = Member {
            app: self.founder.app.clone(),
            signer: self.founder.signer.clone(),
        };
        let state = self.state()?;
        let operations = KeyringMemberAdd {
            state: &state,
            approver: &founder.app,
            member: &extension.keys("Browser extension"),
        }
        .addition()?;
        for operation in operations {
            self.append(&founder, operation)?;
        }
        Ok(())
    }
}

/// The browser extension: one local keyring per app key it protects.
struct Extension {
    directory: KeyringDirectory,
}

impl Extension {
    fn new() -> Self {
        Self {
            directory: KeyringDirectory::empty(),
        }
    }

    /// Protect a new app key, as the extension's passkey or PIN setup does.
    fn protect(&mut self) -> anyhow::Result<Member> {
        let member = Member::new()?;
        let created = self.directory.clone().create_keyring(KeyringCreation {
            label: "Extension",
            app_key: &member.app,
            member_label: MemberLabelState::Unnamed,
        })?;
        self.directory = created.directory;
        Ok(member)
    }

    fn connection_key(
        &self,
        member: &Member,
        local_log: LocalKeyringLog,
    ) -> anyhow::Result<KeyringConnectionKey> {
        Ok(self
            .directory
            .connection_key(&KeyringConnectionKeyRequest {
                app_key: &member.app,
                local_log,
            })?)
    }

    /// `join_keyring_from_log`: with the keyring's log the approval handed
    /// over, the local keyring takes the keyring's id once this app key is
    /// a member there, and the replicated membership is cached.
    fn join(
        &mut self,
        member: &Member,
        keyring: &WebKeyring,
        local_log: LocalKeyringLog,
    ) -> anyhow::Result<()> {
        let state = keyring.state()?;
        let plan = KeyringJoinCompletion {
            directory: &self.directory,
            app_key: &member.app,
            signer: &member.signer,
            state: &state,
            local_log,
        }
        .plan()?;
        let KeyringJoinCompletionPlan::Join(binding) = plan else {
            anyhow::bail!("the web app has not added this app to the keyring");
        };
        if let KeyringInvitationBinding::Adopt { local_keyring_id } = binding {
            self.directory =
                self.directory
                    .clone()
                    .adopt_replicated_keyring(&ReplicatedKeyringAdoption {
                        local_keyring_id: &local_keyring_id,
                        replicated_keyring_id: &keyring.keyring_id,
                        label: AdoptedKeyringLabel::Kept,
                    })?;
        }
        self.sync(member, keyring)
    }

    /// `sync_keyring_log_with_provider`: cache the keyring log's view of
    /// this app key in the local directory.
    fn sync(&mut self, member: &Member, keyring: &WebKeyring) -> anyhow::Result<()> {
        let state = keyring.state()?;
        let projection = ReplicatedMembershipRequest {
            state: &state,
            app_key: &member.app,
        }
        .project()?;
        self.directory =
            self.directory
                .clone()
                .apply_replicated_membership(&ReplicatedKeyringMembership {
                    public_name: &KeyringPublicName::Unpublished,
                    keyring_id: &keyring.keyring_id,
                    app_key: &member.app,
                    members: projection.members,
                    revoked: projection.revoked,
                    own_grants: projection.own_grants,
                    removed_vaults: projection.removed_vaults,
                })?;
        Ok(())
    }

    fn opens(&self, member: &Member, store_id: &StoreId) -> bool {
        self.directory
            .open_vault_dek(KeyringVaultKeyOpening {
                app_key: &member.app,
                store_id: store_id.clone(),
            })
            .is_ok()
    }
}

#[test]
fn the_web_app_adds_the_extension_and_it_joins_from_the_keyring_log() -> anyhow::Result<()> {
    let mut family = WebKeyring::found()?;
    let first = family.create_vault('A')?;
    let other = family.create_vault('B')?;
    let mut extension = Extension::new();
    let key = extension.protect()?;
    let local_log = key.local_log(&[&family]);
    assert_eq!(
        extension.connection_key(&key, local_log)?,
        KeyringConnectionKey::CurrentAppKey
    );

    family.add(&key)?;
    extension.join(&key, &family, local_log)?;

    let state = family.state()?;
    assert_eq!(
        ReplicatedKeyringStanding::of(&state, key.app.app_id()),
        ReplicatedKeyringStanding::ActiveMember
    );
    assert!(extension.opens(&key, &first));
    assert!(extension.opens(&key, &other));
    // The approval is for the keyring, not one vault: every vault pairs from
    // the records it carried, right after the join.
    let plan = KeyringVaultPairingRequest {
        snapshot: &family.snapshot_for(&key)?,
        paired_store_ids: &[],
    }
    .plan();
    assert_eq!(plan.standing, KeyringControlStanding::Member);
    assert_eq!(plan.to_pair.len(), 2);
    assert!(plan.to_pair.contains(&first.to_string()));
    assert!(plan.to_pair.contains(&other.to_string()));
    Ok(())
}

#[test]
fn the_extension_runs_in_the_web_apps_browser_so_it_adds_no_device() -> anyhow::Result<()> {
    let mut family = WebKeyring::found()?;
    let mut extension = Extension::new();
    let key = extension.protect()?;
    family.add(&key)?;

    let snapshot = family.snapshot_for(&family.founder)?;
    assert_eq!(snapshot.members.len(), 2);
    assert_eq!(snapshot.device_count, 1);
    // The device lists both apps, the web app that added the extension first.
    let [device] = snapshot.devices.as_slice() else {
        anyhow::bail!("both apps share one device");
    };
    assert!(device.current);
    let apps = device
        .apps
        .iter()
        .map(|app| app.app_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        apps,
        vec![
            family.founder.app.app_id().as_str(),
            key.app.app_id().as_str()
        ]
    );
    // Each app sees the other on its own device.
    for view in [snapshot.clone(), family.snapshot_for(&key)?] {
        assert!(view.members.iter().all(|member| member.on_current_device));
    }
    // Both apps sit on one device: losing it still loses the keyring.
    let health = KeyringHealth::assess(KeyringHealthAssessment {
        copy_provider_count: 1_usize.into(),
        device_join_provider_count: 1_usize.into(),
        device_count: snapshot.device_count.into(),
        stored_item_count: 3_usize.into(),
        extension_installation: BrowserExtensionInstallation::Installed,
        extension_membership: snapshot.extension_on_this_device,
    });
    assert_eq!(
        KeyringHealthStage::from(health),
        KeyringHealthStage::CopyKept
    );
    assert_eq!(health.next_step(), KeyringNextStep::AddDevice);
    // The joined extension is the one checklist row already done.
    assert!(matches!(
        health.checklist().extension,
        KeyringExtensionStep::Offered(step) if step.state == KeyringProtectionTaskState::Done
    ));
    Ok(())
}

#[test]
fn the_web_app_sees_when_its_browser_extension_has_joined() -> anyhow::Result<()> {
    let mut family = WebKeyring::found()?;
    assert_eq!(
        family
            .snapshot_for(&family.founder)?
            .extension_on_this_device,
        BrowserExtensionMembership::NotJoined
    );

    let mut extension = Extension::new();
    let key = extension.protect()?;
    family.add(&key)?;

    assert_eq!(
        family
            .snapshot_for(&family.founder)?
            .extension_on_this_device,
        BrowserExtensionMembership::Joined
    );
    Ok(())
}

#[test]
fn only_the_app_the_web_app_added_completes_a_join() -> anyhow::Result<()> {
    let mut family = WebKeyring::found()?;
    family.create_vault('A')?;
    let mut extension = Extension::new();
    let key = extension.protect()?;
    let mut other_browser = Extension::new();
    let stranger = other_browser.protect()?;

    family.add(&key)?;
    let joined = other_browser.join(&stranger, &family, LocalKeyringLog::Empty);

    // The log lists no such app: nothing joins.
    assert!(matches!(
        joined.map_err(anyhow::Error::downcast::<VaultError>),
        Err(Ok(_))
    ));
    assert_eq!(
        ReplicatedKeyringStanding::of(&family.state()?, stranger.app.app_id()),
        ReplicatedKeyringStanding::NotListed
    );
    // The refused join leaves the other browser's own keyring as it was.
    assert!(
        other_browser
            .directory
            .keyrings()
            .iter()
            .all(|record| record.keyring_id != family.keyring_id)
    );
    Ok(())
}

#[test]
fn a_vault_created_after_the_join_is_paired_on_the_next_sync() -> anyhow::Result<()> {
    let mut family = WebKeyring::found()?;
    let approved = family.create_vault('A')?;
    let mut extension = Extension::new();
    let key = extension.protect()?;
    family.add(&key)?;
    extension.join(&key, &family, LocalKeyringLog::Empty)?;

    let later = family.create_vault('C')?;
    extension.sync(&key, &family)?;

    assert!(extension.opens(&key, &later));
    let plan = KeyringVaultPairingRequest {
        snapshot: &family.snapshot_for(&key)?,
        paired_store_ids: &[approved.to_string()],
    }
    .plan();
    assert_eq!(plan.to_pair, vec![later.to_string()]);
    assert!(plan.awaiting_grant.is_empty());
    Ok(())
}

#[test]
fn a_keyring_with_no_vault_is_joined_and_pairs_its_first_vault_on_the_next_sync()
-> anyhow::Result<()> {
    let mut family = WebKeyring::found()?;
    let mut extension = Extension::new();
    let key = extension.protect()?;
    let local_log = key.local_log(&[&family]);

    // The web app adds the extension to a keyring with no vault yet: the
    // join needs none.
    family.add(&key)?;
    extension.join(&key, &family, local_log)?;

    assert_eq!(
        ReplicatedKeyringStanding::of(&family.state()?, key.app.app_id()),
        ReplicatedKeyringStanding::ActiveMember
    );
    let joined = KeyringVaultPairingRequest {
        snapshot: &family.snapshot_for(&key)?,
        paired_store_ids: &[],
    }
    .plan();
    assert_eq!(joined.standing, KeyringControlStanding::Member);
    assert!(joined.to_pair.is_empty());
    assert!(joined.awaiting_grant.is_empty());

    // The keyring's first vault is encrypted to the extension too.
    let first = family.create_vault('F')?;
    extension.sync(&key, &family)?;

    assert!(extension.opens(&key, &first));
    let plan = KeyringVaultPairingRequest {
        snapshot: &family.snapshot_for(&key)?,
        paired_store_ids: &[],
    }
    .plan();
    assert_eq!(plan.to_pair, vec![first.to_string()]);
    assert!(plan.awaiting_grant.is_empty());
    Ok(())
}

#[test]
fn a_second_keyring_joins_with_a_second_app_key() -> anyhow::Result<()> {
    let mut family = WebKeyring::found()?;
    let family_vault = family.create_vault('A')?;
    let mut work = WebKeyring::found()?;
    let work_vault = work.create_vault('W')?;
    let mut extension = Extension::new();
    let family_key = extension.protect()?;
    family.add(&family_key)?;
    extension.join(&family_key, &family, LocalKeyringLog::Empty)?;

    // The key that joined the family cannot join work as well.
    let family_log = family_key.local_log(&[&family, &work]);
    assert_eq!(
        extension.connection_key(&family_key, family_log)?,
        KeyringConnectionKey::NewAppKey
    );
    // Its connect request therefore carries a new key. Were a keyring to add
    // the family key anyway, the extension refuses to join it with that key.
    let mut school = WebKeyring::found()?;
    school.create_vault('S')?;
    school.add(&family_key)?;
    let refused = extension.join(&family_key, &school, family_log);
    assert!(matches!(
        refused.map_err(anyhow::Error::downcast::<VaultError>),
        Err(Ok(VaultError::MultiDevice(
            MultiDeviceError::AppKeyBelongsToAnotherKeyring { .. }
        )))
    ));

    // "Connect another keyring" protects a second key, which joins work.
    let work_key = extension.protect()?;
    let work_log = work_key.local_log(&[&family, &work]);
    assert_eq!(
        extension.connection_key(&work_key, work_log)?,
        KeyringConnectionKey::CurrentAppKey
    );
    work.add(&work_key)?;
    extension.join(&work_key, &work, work_log)?;

    assert_eq!(extension.directory.keyrings().len(), 2);
    assert!(extension.opens(&family_key, &family_vault));
    assert!(extension.opens(&work_key, &work_vault));
    assert!(!extension.opens(&family_key, &work_vault));
    Ok(())
}
