//! Only new-generation migration and erase coordinators take this lock. Old
//! binaries' writes are serialized by the source `IndexedDB` transaction.
use crate::NookError;
use js_sys::{Error, Promise, Undefined};
use std::future::Future;
use wasm_bindgen::{closure::Closure, prelude::wasm_bindgen};
use wasm_bindgen_futures::{JsFuture, future_to_promise_typed};

#[wasm_bindgen]
extern "C" {
    /// The browser holds the exclusive lock until the callback's promise resolves.
    #[wasm_bindgen(catch, js_namespace = ["navigator", "locks"])]
    fn request(
        name: &str,
        operation: &Closure<dyn FnMut() -> Promise<Undefined>>,
    ) -> Result<Promise<Undefined>, Error>;
}

pub(super) struct GenerationLock;

impl GenerationLock {
    fn unavailable() -> NookError {
        NookError::IndexedDb("This browser cannot lock the local vault for migration".into())
    }

    pub(super) async fn run<T: 'static>(
        operation: impl Future<Output = Result<T, NookError>> + 'static,
    ) -> Result<T, NookError> {
        let (tx, rx) = flume::bounded(1);
        let callback = Closure::once(move || {
            future_to_promise_typed(async move {
                let _sent = tx.try_send(operation.await);
                Ok(Undefined::UNDEFINED)
            })
        });
        let pending =
            request("nook.simple.vault-generation", &callback).map_err(|_| Self::unavailable())?;
        JsFuture::from(pending)
            .await
            .map_err(|_| Self::unavailable())?;
        rx.try_recv().map_err(|_| Self::unavailable())?
    }
}
