//! Status delivery shares one queue. The UI can wait on a detached receiver
//! without keeping the vault manager borrowed or extending the sender lifetime.

use super::NookVaultManager;
use crate::{NookError, NookRejection, TypedOutput};
use flume::{Receiver, RecvError};
use nook_core::EnginePrecondition;
use serde::{Deserialize, Serialize};
use std::iter;
use tsify::{Ts, Tsify};
use wasm_bindgen::prelude::wasm_bindgen;

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, Tsify, derive_more::From)]
#[serde(transparent)]
pub struct NookVaultStatusMessage(String);

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(tag = "kind")]
pub enum NookVaultStatusBatch {
    Messages {
        messages: Vec<NookVaultStatusMessage>,
    },
    Closed,
}

#[wasm_bindgen]
pub struct NookVaultStatusReceiver {
    rx: Receiver<String>,
}

#[wasm_bindgen]
impl NookVaultStatusReceiver {
    /// Wait for one message, then deliver only the already queued backlog.
    /// Closed means all senders have gone and no further reads are necessary.
    pub async fn next_status_batch(&self) -> Result<Ts<NookVaultStatusBatch>, NookRejection> {
        let batch = match self.rx.recv_async().await {
            Ok(first) => NookVaultStatusBatch::Messages {
                messages: iter::once(first)
                    .chain(self.rx.drain())
                    .map(NookVaultStatusMessage::from)
                    .collect(),
            },
            Err(RecvError::Disconnected) => NookVaultStatusBatch::Closed,
        };
        Ok(batch.encode()?)
    }
}

#[wasm_bindgen]
impl NookVaultManager {
    /// Use one consumer per manager. Detached and direct reads compete for
    /// the same messages. Free the receiver after the final read settles.
    pub fn status_receiver(&self) -> NookVaultStatusReceiver {
        NookVaultStatusReceiver {
            rx: self.status.rx.clone(),
        }
    }

    /// Await a single message while borrowing the manager.
    pub async fn next_status(&self) -> Result<String, NookRejection> {
        let msg = self
            .status
            .rx
            .recv_async()
            .await
            .map_err(|RecvError::Disconnected| {
                NookError::Precondition(EnginePrecondition::StatusChannelClosed)
            })?;
        Ok(msg)
    }

    /// Drain all queued status messages without blocking.
    pub fn drain_status_log(&self) -> Vec<String> {
        let mut messages = Vec::new();
        while let Ok(message) = self.status.rx.try_recv() {
            messages.push(message);
        }
        messages
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TypedInput;
    use futures_util::poll;
    use nook_core::{EngineFailure, NookFailure};
    use std::pin::pin;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    async fn direct_status_rejects_a_closed_channel_with_its_typed_precondition() {
        let mut manager = NookVaultManager::new();
        // Detach the manager's sender to exercise direct reads after disconnect.
        let (replacement, _receiver) = flume::unbounded();
        manager.status.tx = replacement;
        assert!(matches!(
            manager.next_status().await,
            Err(rejection) if NookFailure::from(&rejection) == NookFailure::Engine(
                EngineFailure::Precondition(EnginePrecondition::StatusChannelClosed)
            )
        ));
    }

    #[wasm_bindgen_test]
    async fn detached_status_delivers_each_queued_message_once_before_closing()
    -> Result<(), NookRejection> {
        let manager = NookVaultManager::new();
        assert!(manager.status.tx.send("FIRST".to_owned()).is_ok());
        let receiver = manager.status_receiver();
        assert!(manager.status.tx.send("SECOND".to_owned()).is_ok());
        drop(manager);

        assert_eq!(
            receiver.next_status_batch().await?.decode()?,
            NookVaultStatusBatch::Messages {
                messages: vec![
                    NookVaultStatusMessage::from("FIRST".to_owned()),
                    NookVaultStatusMessage::from("SECOND".to_owned()),
                ],
            }
        );
        assert_eq!(
            receiver.next_status_batch().await?.decode()?,
            NookVaultStatusBatch::Closed
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn pending_status_releases_the_manager_and_wakes_on_send_and_shutdown()
    -> Result<(), NookRejection> {
        let manager = NookVaultManager::new();
        let receiver = manager.status_receiver();
        let mut pending = pin!(receiver.next_status_batch());
        assert!(poll!(&mut pending).is_pending());
        assert!(manager.status.tx.send("READY".to_owned()).is_ok());
        assert_eq!(
            pending.await?.decode()?,
            NookVaultStatusBatch::Messages {
                messages: vec![NookVaultStatusMessage::from("READY".to_owned())],
            }
        );
        assert!(manager.drain_status_log().is_empty());
        let mut closing = pin!(receiver.next_status_batch());
        assert!(poll!(&mut closing).is_pending());
        drop(manager);
        assert_eq!(closing.await?.decode()?, NookVaultStatusBatch::Closed);
        Ok(())
    }
}
