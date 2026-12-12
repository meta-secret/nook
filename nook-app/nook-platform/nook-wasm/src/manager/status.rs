//! Status delivery shares one queue. The UI can wait on a detached receiver
//! without keeping the vault manager borrowed or extending the sender lifetime.

use super::NookVaultManager;
use crate::{NookError, TypedOutput};
use flume::{Receiver, RecvError};
use serde::{Deserialize, Serialize};
use std::iter;
use tsify::{Ts, Tsify};
use wasm_bindgen::{JsError, prelude::wasm_bindgen};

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
    pub async fn next_status_batch(&self) -> Result<Ts<NookVaultStatusBatch>, JsError> {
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
    pub async fn next_status(&self) -> Result<String, JsError> {
        let msg = self
            .status
            .rx
            .recv_async()
            .await
            .map_err(|e| NookError::Channel(format!("Receive error: {}", e)))?;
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
    use std::pin::pin;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    async fn detached_status_delivers_each_queued_message_once_before_closing()
    -> Result<(), JsError> {
        let manager = NookVaultManager::new();
        manager.status.tx.send("FIRST".to_owned())?;
        let receiver = manager.status_receiver();
        manager.status.tx.send("SECOND".to_owned())?;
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
    -> Result<(), JsError> {
        let manager = NookVaultManager::new();
        let receiver = manager.status_receiver();
        let mut pending = pin!(receiver.next_status_batch());
        assert!(poll!(&mut pending).is_pending());
        manager.status.tx.send("READY".to_owned())?;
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
