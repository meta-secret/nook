//! Only new-generation migration and erase coordinators take this lock. Old
//! binaries' writes are serialized by the source `IndexedDB` transaction.
use crate::NookError;
use js_sys::{Function, Promise, Reflect};
use std::future::Future;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use wasm_bindgen_futures::{JsFuture, future_to_promise};

pub(super) struct GenerationLock;

impl GenerationLock {
    fn unavailable() -> NookError {
        NookError::IndexedDb("This browser cannot lock the local vault for migration".into())
    }

    pub(super) async fn run<T: 'static>(
        operation: impl Future<Output = Result<T, NookError>> + 'static,
    ) -> Result<T, NookError> {
        let window = web_sys::window().ok_or_else(Self::unavailable)?;
        let locks = Reflect::get(window.navigator().as_ref(), &JsValue::from_str("locks"))
            .map_err(|_| Self::unavailable())?;
        let request = Reflect::get(&locks, &JsValue::from_str("request"))
            .and_then(JsCast::dyn_into::<Function>)
            .map_err(|_| Self::unavailable())?;
        let (tx, rx) = flume::bounded(1);
        let callback = Closure::once(move |_: JsValue| {
            future_to_promise(async move {
                let _sent = tx.try_send(operation.await);
                Ok(JsValue::UNDEFINED)
            })
        });
        let pending = request
            .call2(
                &locks,
                &JsValue::from_str("nook.simple.vault-generation"),
                callback.as_ref(),
            )
            .and_then(JsCast::dyn_into::<Promise>)
            .map_err(|_| Self::unavailable())?;
        JsFuture::from(pending)
            .await
            .map_err(|_| Self::unavailable())?;
        rx.try_recv().map_err(|_| Self::unavailable())?
    }
}
