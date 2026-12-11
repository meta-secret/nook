//! Exclusive browser locks used by origin-local storage operations that span databases.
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

pub(crate) enum BrowserStorageLock {
    VaultGeneration,
    ExtensionPairing,
}

impl BrowserStorageLock {
    fn name(&self) -> &'static str {
        match self {
            Self::VaultGeneration => "nook.simple.vault-generation",
            Self::ExtensionPairing => "nook.extension.pairing",
        }
    }

    fn unavailable(&self) -> NookError {
        NookError::IndexedDb(format!("Browser storage lock unavailable: {}", self.name()))
    }

    pub(crate) async fn run<T: 'static>(
        &self,
        operation: impl Future<Output = Result<T, NookError>> + 'static,
    ) -> Result<T, NookError> {
        let (tx, rx) = flume::bounded(1);
        let callback = Closure::once(move || {
            future_to_promise_typed(async move {
                let _sent = tx.try_send(operation.await);
                Ok(Undefined::UNDEFINED)
            })
        });
        let pending = request(self.name(), &callback).map_err(|_| self.unavailable())?;
        JsFuture::from(pending)
            .await
            .map_err(|_| self.unavailable())?;
        rx.try_recv().map_err(|_| self.unavailable())?
    }
}
