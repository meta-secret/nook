//! The pending Simple-genesis marker in the keyring store.
use super::{PENDING_SIMPLE_GENESIS_KEY, PendingSimpleGenesis};
use crate::storage::indexed_db::{ReadStringRecordRequest, RecordContext, StoredStringRecord};
use crate::storage::keyring::SimpleGenesisProgress;
use crate::{NookDatabase, NookError};

impl NookDatabase {
    pub(super) async fn load_pending_genesis(
        store: &rexie::Store,
    ) -> Result<SimpleGenesisProgress, NookError> {
        match Self::read_string_record(ReadStringRecordRequest {
            store,
            key: PENDING_SIMPLE_GENESIS_KEY,
            context: RecordContext::PendingSimpleGenesis,
        })
        .await?
        {
            StoredStringRecord::MissingKey => Ok(SimpleGenesisProgress::NotPending),
            StoredStringRecord::Stored(raw) => {
                PendingSimpleGenesis::try_from(raw.as_str()).map(SimpleGenesisProgress::from)
            }
        }
    }
}
