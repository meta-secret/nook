//! Signed histories shared by issuance and directory-transition tests.
use super::{VaultReconciliation, VaultReconciliationRequest, VerifiedVaultReconciliation};
use crate::{
    AppKey, AppendEventInput, EpochMetadataState, EpochVaultName, EventGraph, EventGraphInsert,
    EventGraphRejection, EventId, EventInsertStatus, IsoTimestamp, MemberLabel, SigningIdentity,
    StoreId, VaultEvent, VaultKeys, VaultOperation,
};
use nook_auth2::Sha256Hex;
use std::mem;

// Both the graph admission boundary and the signed store identity start here.
const STORE: &str = "store_testtoken11";

#[derive(Clone)]
pub(super) struct SignedVault {
    pub(super) app: AppKey,
    pub(super) signing: SigningIdentity,
    pub(super) graph: EventGraph,
    pub(super) store_id: StoreId,
    pub(super) key_epoch: EventId,
    pub(super) checkpoint: EventId,
    pub(super) keys: VaultKeys,
}

impl SignedVault {
    pub(super) fn new() -> anyhow::Result<Self> {
        let (signing, _) = SigningIdentity::generate()?;
        let epoch = EventId::from_sha256_hex(&"a0".repeat(32))?;
        let mut vault = Self {
            app: AppKey::generate()?,
            signing,
            graph: EventGraph::new(),
            store_id: StoreId::parse(STORE)?,
            key_epoch: epoch.clone(),
            checkpoint: epoch,
            keys: VaultKeys::generate()?,
        };
        vault.append(vec![
            VaultOperation::VaultImported {
                source_content_hash: Sha256Hex::from_bytes(b"genesis"),
                secrets: Vec::new(),
            },
            vault.approval(&vault.app, &vault.signing)?,
        ])?;
        Ok(vault)
    }

    pub(super) fn request(&self) -> VaultReconciliationRequest<'_> {
        VaultReconciliationRequest {
            graph: &self.graph,
            app_key: &self.app,
            store_id: &self.store_id,
            key_epoch: &self.key_epoch,
            checkpoint: &self.checkpoint,
        }
    }

    pub(super) fn verified(&self) -> anyhow::Result<VerifiedVaultReconciliation<'_>> {
        match VerifiedVaultReconciliation::verify(self.request())? {
            VaultReconciliation::Verified(proof) => Ok(proof),
            VaultReconciliation::LocalOnly => anyhow::bail!("expected a full-key grant"),
        }
    }

    pub(super) fn approval(
        &self,
        app: &AppKey,
        signing: &SigningIdentity,
    ) -> anyhow::Result<VaultOperation> {
        Ok(VaultOperation::JoinApproved {
            device_id: app.app_id().clone(),
            encryption_public_key: app.public_key(),
            signing_public_key: signing.public_key(),
            label: MemberLabel::from("Member".to_owned()),
            secrets_key_ciphertext: self.keys.secrets_key.seal_for(&app.public_key())?,
            members_key_ciphertext: self.keys.members_key.seal_for(&app.public_key())?,
        })
    }

    pub(super) fn approve(&mut self, peer: &AppKey) -> anyhow::Result<()> {
        let (signing, _) = SigningIdentity::generate()?;
        self.append(vec![self.approval(peer, &signing)?])
    }

    pub(super) fn advance_checkpoint(&mut self) -> anyhow::Result<()> {
        self.append(Vec::new())
    }

    pub(super) fn rotate(&mut self) -> anyhow::Result<()> {
        self.revoke(&AppKey::generate()?)
    }

    pub(super) fn revoke(&mut self, peer: &AppKey) -> anyhow::Result<()> {
        self.append(vec![VaultOperation::DeviceRevoked {
            device_id: peer.app_id().clone(),
        }])?;
        self.key_epoch = self.checkpoint.clone();
        self.keys = VaultKeys::generate()?;
        let rotated = self
            .app
            .auth_record(&self.keys.secrets_key, &self.keys.members_key)?;
        self.append(vec![VaultOperation::EpochCheckpoint {
            secrets: Vec::new(),
            members_checkpoint_hash: Sha256Hex::from_bytes(b"members"),
            rotated_meta_records: EpochMetadataState::from(vec![rotated]),
            vault_name: EpochVaultName::Unnamed,
        }])
    }

    pub(super) fn sign(
        &self,
        parents: Vec<EventId>,
        operations: Vec<VaultOperation>,
    ) -> anyhow::Result<VaultEvent> {
        let (event, _) = AppendEventInput {
            store_id: &self.store_id,
            actor_id: &self.signing.actor_id()?,
            signing_identity: &self.signing,
            parents,
            key_epoch: &self.key_epoch,
            created_at: &IsoTimestamp::parse("2026-08-15T00:00:00Z")?,
            operations,
        }
        .build()?;
        Ok(event)
    }

    pub(super) fn append(&mut self, operations: Vec<VaultOperation>) -> anyhow::Result<()> {
        let event = self.sign(self.graph.heads(), operations)?;
        self.checkpoint = event.id()?;
        let status = self.insert(event)?;
        anyhow::ensure!(status == EventInsertStatus::Applied);
        Ok(())
    }

    pub(super) fn insert(&mut self, event: VaultEvent) -> anyhow::Result<EventInsertStatus> {
        let applied = mem::take(&mut self.graph)
            .insert(EventGraphInsert {
                event,
                expected_store_id: STORE,
            })
            .map_err(EventGraphRejection::into_cause)?;
        self.graph = applied.graph;
        Ok(applied.status)
    }
}
