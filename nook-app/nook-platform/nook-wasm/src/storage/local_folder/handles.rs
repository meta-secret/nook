#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

//! Handle registry and bound browser operations for local-folder transport.
use super::{NookLocalFolderConfig, OpenedLocalFolder};
use crate::NookDatabase;
use crate::NookError;
use js_sys::{Boolean, Date, Function, JsString, Math, Object, Promise, Reflect};
use nook_core::BrowserFailure;
use rexie::{ObjectStore, Rexie, TransactionMode};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

const DB_NAME: &str = "nook_file_sync";
const STORE_NAME: &str = "directory_handles";
thread_local! {
    static MEMORY_HANDLES: Rc<RefCell<HashMap<String, Object>>> = Rc::new(RefCell::new(HashMap::new()));
}

/// Registry instances share the browser task's existing in-memory handle cache.
pub(crate) struct LocalFolderHandles {
    memory: Rc<RefCell<HashMap<String, Object>>>,
}
impl LocalFolderHandles {
    #[must_use]
    pub(crate) fn current() -> Self {
        Self {
            memory: MEMORY_HANDLES.with(Rc::clone),
        }
    }
}
pub(super) enum FolderMethod {
    Unsupported,
    Callable(Function),
}
enum SavedFolderHandle {
    Unregistered,
    Registered(Object),
}
struct FolderRegistration<'a> {
    handle_id: &'a str,
    handle: Object,
}

/// An observed browser object, without a permission or authenticity claim.
#[derive(derive_more::From)]
pub(super) struct FolderObject<'a> {
    pub(super) object: &'a Object,
}
#[derive(Clone, Copy)]
pub(super) struct FolderCallArgument<'a> {
    pub(super) name: &'a str,
    pub(super) argument: &'a Object,
}
pub(super) struct FolderPromise {
    pub(super) value: Object,
}
#[derive(derive_more::From)]
pub(super) struct FolderFailure<'a> {
    value: &'a Object,
}
#[derive(Clone, Copy)]
pub(super) enum ChildLookup {
    Existing,
    Create,
}
#[derive(Clone, Copy)]
pub(super) struct ChildLookupRequest<'a> {
    pub(super) name: &'a str,
    pub(super) lookup: ChildLookup,
}
impl FolderFailure<'_> {
    pub(super) fn into_error(self, context: &str) -> NookError {
        let value = self.value;
        let message = value
            .as_string()
            .or_else(|| {
                Reflect::get(value, &JsString::from("message"))
                    .ok()
                    .and_then(|message| message.as_string())
            })
            .unwrap_or_else(|| "JavaScript error".to_owned());
        NookError::Database(format!("{context}: {message}"))
    }
}

impl FolderObject<'_> {
    pub(super) fn property(&self, property: &str) -> Result<Object, NookError> {
        let target = self.object;
        Reflect::get(target, &JsString::from(property))
            .map(JsCast::unchecked_into)
            .map_err(|e| {
                FolderFailure::from(e.unchecked_ref::<Object>())
                    .into_error(&format!("Could not read {property}"))
            })
    }
}

impl FolderObject<'_> {
    pub(super) fn method(&self, name: &str) -> Result<FolderMethod, NookError> {
        let target = self.object;
        let value = FolderObject::from(target).property(name)?;
        if value.is_undefined() || value.is_null() {
            return Ok(FolderMethod::Unsupported);
        }
        value
            .dyn_into::<Function>()
            .map(FolderMethod::Callable)
            .map_err(|_| NookError::Database(format!("{name} is not a function.")))
    }
}

impl FolderPromise {
    pub(super) async fn resolve(self, context: &str) -> Result<Object, NookError> {
        let value = self.value;
        let promise: Promise = value.unchecked_into();
        JsFuture::from(promise)
            .await
            .map(JsCast::unchecked_into)
            .map_err(|e| FolderFailure::from(e.unchecked_ref::<Object>()).into_error(context))
    }
}

impl FolderObject<'_> {
    pub(super) async fn call(&self, name: &str) -> Result<Object, NookError> {
        let target = self.object;
        let FolderMethod::Callable(function) = FolderObject::from(target).method(name)? else {
            return Err(NookError::Database(format!("{name} is missing.")));
        };
        let promise = function
            .call0(target)
            .map(JsCast::unchecked_into)
            .map_err(|e| {
                FolderFailure::from(e.unchecked_ref::<Object>())
                    .into_error(&format!("{name} call failed"))
            })?;
        FolderPromise { value: promise }
            .resolve(&format!("{name} failed"))
            .await
    }
}

impl FolderObject<'_> {
    pub(super) async fn call_with(
        &self,
        call: FolderCallArgument<'_>,
    ) -> Result<Object, NookError> {
        let target = self.object;
        let FolderCallArgument {
            name,
            argument: arg,
        } = call;
        let FolderMethod::Callable(function) = FolderObject::from(target).method(name)? else {
            return Err(NookError::Database(format!("{name} is missing.")));
        };
        let promise = function
            .call1(target, arg)
            .map(JsCast::unchecked_into)
            .map_err(|e| {
                FolderFailure::from(e.unchecked_ref::<Object>())
                    .into_error(&format!("{name} call failed"))
            })?;
        FolderPromise { value: promise }
            .resolve(&format!("{name} failed"))
            .await
    }
}

impl TryFrom<ChildLookup> for Object {
    type Error = NookError;

    fn try_from(lookup: ChildLookup) -> Result<Self, Self::Error> {
        let name = "create";
        let value = matches!(lookup, ChildLookup::Create);
        let object = Object::new();
        Reflect::set(&object, &JsString::from(name), &Boolean::from(value)).map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>())
                .into_error("Could not build options object")
        })?;
        Ok(object)
    }
}

impl FolderObject<'_> {
    fn permission_descriptor() -> Result<Object, NookError> {
        let object = Object::new();
        Reflect::set(
            &object,
            &JsString::from("mode"),
            &JsString::from("readwrite"),
        )
        .map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>())
                .into_error("Could not build permission descriptor")
        })?;
        Ok(object)
    }
}

impl LocalFolderHandles {
    async fn open_database() -> Result<Rexie, NookError> {
        Rexie::builder(DB_NAME)
            .version(1)
            .add_object_store(ObjectStore::new(STORE_NAME).key_path("id"))
            .build()
            .await
            .map_err(|e| NookError::IndexedDb(format!("Local folder IndexedDB build error: {e:?}")))
    }
}

impl LocalFolderHandles {
    pub(crate) async fn clear(&self) -> Result<(), NookError> {
        let rexie = Self::open_database().await?;
        let transaction = rexie
            .transaction(&[STORE_NAME], TransactionMode::ReadWrite)
            .map_err(|e| {
                NookError::IndexedDb(format!("Local folder clear transaction error: {e:?}"))
            })?;
        transaction
            .store(STORE_NAME)
            .map_err(|e| NookError::IndexedDb(format!("Local folder clear store error: {e:?}")))?
            .clear()
            .await
            .map_err(|e| NookError::IndexedDb(format!("Local folder clear error: {e:?}")))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|e| {
                NookError::IndexedDb(format!("Local folder clear completion error: {e:?}"))
            })?;
        self.memory.borrow_mut().clear();
        Ok(())
    }
}

impl LocalFolderHandles {
    async fn store(&self, registration: FolderRegistration<'_>) -> Result<(), NookError> {
        let FolderRegistration { handle_id, handle } = registration;
        let rexie = Self::open_database().await?;
        let transaction = rexie
            .transaction(&[STORE_NAME], TransactionMode::ReadWrite)
            .map_err(|e| NookError::IndexedDb(format!("Local folder transaction error: {e:?}")))?;
        let store = transaction
            .store(STORE_NAME)
            .map_err(|e| NookError::IndexedDb(format!("Local folder store error: {e:?}")))?;
        let row = Object::new();
        Reflect::set(&row, &JsString::from("id"), &JsString::from(handle_id)).map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>())
                .into_error("Could not store local folder id")
        })?;
        Reflect::set(&row, &JsString::from("handle"), &handle).map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>())
                .into_error("Could not store local folder handle")
        })?;
        store
            .put(&row, None)
            .await
            .map_err(|e| NookError::IndexedDb(format!("Local folder handle put error: {e:?}")))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|e| {
                NookError::IndexedDb(format!("Local folder transaction done error: {e:?}"))
            })?;
        self.memory
            .borrow_mut()
            .insert(handle_id.to_owned(), handle);
        Ok(())
    }
}

impl LocalFolderHandles {
    async fn load(&self, handle_id: &str) -> Result<SavedFolderHandle, NookError> {
        if let Some(handle) = self.memory.borrow().get(handle_id).cloned() {
            return Ok(SavedFolderHandle::Registered(handle));
        }

        let rexie = Self::open_database().await?;
        let transaction = rexie
            .transaction(&[STORE_NAME], TransactionMode::ReadOnly)
            .map_err(|e| NookError::IndexedDb(format!("Local folder transaction error: {e:?}")))?;
        let store = transaction
            .store(STORE_NAME)
            .map_err(|e| NookError::IndexedDb(format!("Local folder store error: {e:?}")))?;
        let key = JsString::from(handle_id);
        let row = store
            .get(key.into())
            .await
            .map_err(|e| NookError::IndexedDb(format!("Local folder handle get error: {e:?}")))?;
        transaction.done().await.map_err(|e| {
            NookError::IndexedDb(format!("Local folder transaction done error: {e:?}"))
        })?;

        let Some(row) = row.filter(|value| !value.is_undefined() && !value.is_null()) else {
            return Ok(SavedFolderHandle::Unregistered);
        };
        let row: Object = row.unchecked_into();
        let handle = FolderObject::from(&row).property("handle")?;
        if handle.is_undefined() || handle.is_null() {
            return Ok(SavedFolderHandle::Unregistered);
        }
        self.memory
            .borrow_mut()
            .insert(handle_id.to_owned(), handle.clone());
        Ok(SavedFolderHandle::Registered(handle))
    }
}

impl LocalFolderHandles {
    pub(crate) async fn remove(&self, handle_id: String) -> Result<(), NookError> {
        if handle_id.trim().is_empty() {
            return Ok(());
        }
        let rexie = Self::open_database().await?;
        let transaction = rexie
            .transaction(&[STORE_NAME], TransactionMode::ReadWrite)
            .map_err(|e| NookError::IndexedDb(format!("Local folder transaction error: {e:?}")))?;
        let store = transaction
            .store(STORE_NAME)
            .map_err(|e| NookError::IndexedDb(format!("Local folder store error: {e:?}")))?;
        store
            .delete(JsString::from(handle_id.as_str()).into())
            .await
            .map_err(|e| {
                NookError::IndexedDb(format!("Local folder handle delete error: {e:?}"))
            })?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|e| {
                NookError::IndexedDb(format!("Local folder transaction done error: {e:?}"))
            })?;
        self.memory.borrow_mut().remove(&handle_id);
        Ok(())
    }
}

impl NookLocalFolderConfig {
    #[must_use]
    pub(crate) fn is_supported() -> bool {
        web_sys::window().is_some_and(|window| {
            matches!(
                FolderObject::from(&Object::from(window)).method("showDirectoryPicker"),
                Ok(FolderMethod::Callable(_))
            )
        })
    }
}

#[derive(strum::EnumString)]
#[strum(serialize_all = "lowercase")]
enum FolderPermission {
    Granted,
    Prompt,
    Denied,
}

impl FolderObject<'_> {
    pub(super) async fn observe_write_permission(&self) -> Result<(), NookError> {
        let handle = self.object;
        let descriptor = Self::permission_descriptor()?;
        let FolderMethod::Callable(query) = FolderObject::from(handle).method("queryPermission")?
        else {
            return Ok(());
        };
        let current = FolderPromise {
            value: query
                .call1(handle, &descriptor)
                .map(JsCast::unchecked_into)
                .map_err(|e| {
                    FolderFailure::from(e.unchecked_ref::<Object>())
                        .into_error("queryPermission call failed")
                })?,
        }
        .resolve("queryPermission failed")
        .await?
        .as_string();
        if current
            .as_deref()
            .is_none_or(|state| matches!(state.parse(), Ok(FolderPermission::Granted)))
        {
            return Ok(());
        }

        let FolderMethod::Callable(request) =
            FolderObject::from(handle).method("requestPermission")?
        else {
            return Err(NookError::Database(
                "Folder permission was not granted.".to_owned(),
            ));
        };
        let requested = FolderPromise {
            value: request
                .call1(handle, &descriptor)
                .map(JsCast::unchecked_into)
                .map_err(|e| {
                    FolderFailure::from(e.unchecked_ref::<Object>())
                        .into_error("requestPermission call failed")
                })?,
        }
        .resolve("requestPermission failed")
        .await?
        .as_string();
        if !requested
            .as_deref()
            .is_some_and(|state| matches!(state.parse(), Ok(FolderPermission::Granted)))
        {
            return Err(NookError::Database(
                "Folder permission was not granted.".to_owned(),
            ));
        }
        Ok(())
    }
}

impl NookLocalFolderConfig {
    fn random_handle_id() -> String {
        format!(
            "folder_{}_{}",
            Date::now().round(),
            Math::random().to_string().replace("0.", "")
        )
    }
}

impl NookLocalFolderConfig {
    /// Show automation-specific guidance only after the actual picker
    /// rejected the request. The browser's exception text stays private.
    fn picker_failure(navigator: &Object) -> NookError {
        let automated = Reflect::get(navigator, &JsString::from("webdriver"))
            .ok()
            .and_then(|value| value.as_bool());
        match automated {
            Some(true) => NookError::Browser(BrowserFailure::LocalFolderAutomationUnavailable),
            Some(false) | None => NookError::Browser(BrowserFailure::LocalFolderUnavailable),
        }
    }

    pub(crate) async fn choose() -> Result<Self, NookError> {
        let window =
            web_sys::window().ok_or(NookError::Browser(BrowserFailure::LocalFolderUnsupported))?;
        let navigator = window.navigator();
        let window: Object = window.into();
        let FolderMethod::Callable(picker) =
            FolderObject::from(&window).method("showDirectoryPicker")?
        else {
            return Err(NookError::Browser(BrowserFailure::LocalFolderUnsupported));
        };
        let options = Object::new();
        Reflect::set(
            &options,
            &JsString::from("id"),
            &JsString::from("nook-local-backup"),
        )
        .map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>())
                .into_error("Could not build directory picker options")
        })?;
        Reflect::set(
            &options,
            &JsString::from("mode"),
            &JsString::from("readwrite"),
        )
        .map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>())
                .into_error("Could not build directory picker options")
        })?;
        let selected = picker
            .call1(&window, &options)
            .map_err(|_| Self::picker_failure(&navigator))?;
        let handle: Object = JsFuture::from(Promise::resolve(&selected))
            .await
            .map(JsCast::unchecked_into)
            .map_err(|_| Self::picker_failure(&navigator))?;
        FolderObject::from(&handle)
            .observe_write_permission()
            .await?;
        let directory_name = FolderObject::from(&handle)
            .property("name")?
            .as_string()
            .unwrap_or_default();
        let handle_id = Self::random_handle_id();
        LocalFolderHandles::current()
            .store(FolderRegistration {
                handle_id: &handle_id,
                handle,
            })
            .await?;
        Ok(NookLocalFolderConfig {
            directory_name,
            handle_id,
        })
    }
}

impl LocalFolderHandles {
    pub(crate) async fn open_folder(
        &self,
        handle_id: &str,
    ) -> Result<OpenedLocalFolder, NookError> {
        if handle_id.trim().is_empty() {
            return Err(NookError::Database(
                "Choose a local backup folder before syncing.".to_owned(),
            ));
        }
        let SavedFolderHandle::Registered(handle) = self.load(handle_id).await? else {
            return Err(NookError::Database(
                "Reconnect this local backup folder before syncing.".to_owned(),
            ));
        };
        FolderObject::from(&handle)
            .observe_write_permission()
            .await?;
        Ok(OpenedLocalFolder { root: handle })
    }
}

/// Folders for browser tests: the browser's private file system stands in
/// for a folder the person picked.
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod private_folders {
    use super::super::LocalFolderEventWrite;
    use super::{FolderRegistration, LocalFolderHandles};
    use js_sys::{Boolean, Function, JsString, Object, Promise, Reflect};
    use nook_core::{EventId, EventStorageBytes, KeyringId, PlacedNamespace};
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    impl LocalFolderHandles {
        /// A folder named `handle_id` in the browser's private file system,
        /// registered under that id as if the person had picked it. The same id
        /// opens the same folder again.
        pub(crate) async fn register_private_folder(&self, handle_id: &str) -> anyhow::Result<()> {
            let fail = |error| anyhow::anyhow!("{error:?}");
            let navigator =
                Reflect::get(&js_sys::global(), &JsString::from("navigator")).map_err(fail)?;
            let storage = Reflect::get(&navigator, &JsString::from("storage")).map_err(fail)?;
            let get_directory: Function = Reflect::get(&storage, &JsString::from("getDirectory"))
                .map_err(fail)?
                .dyn_into()
                .map_err(fail)?;
            let root: Object = JsFuture::from(
                get_directory
                    .call0(&storage)
                    .map_err(fail)?
                    .dyn_into::<Promise>()
                    .map_err(fail)?,
            )
            .await
            .map_err(fail)?
            .dyn_into()
            .map_err(fail)?;
            let open_directory: Function =
                Reflect::get(&root, &JsString::from("getDirectoryHandle"))
                    .map_err(fail)?
                    .dyn_into()
                    .map_err(fail)?;
            let options = Object::new();
            Reflect::set(&options, &JsString::from("create"), &Boolean::from(true))
                .map_err(fail)?;
            let handle: Object = JsFuture::from(
                open_directory
                    .call2(&root, &JsString::from(handle_id), &options)
                    .map_err(fail)?
                    .dyn_into::<Promise>()
                    .map_err(fail)?,
            )
            .await
            .map_err(fail)?
            .dyn_into()
            .map_err(fail)?;
            self.store(FolderRegistration { handle_id, handle }).await?;
            Ok(())
        }

        /// Put a keyring's control log into a registered folder, as a device
        /// of the keyring syncing there does.
        pub(crate) async fn write_keyring_log(
            &self,
            handle_id: &str,
            keyring_id: &KeyringId,
            events: &[(EventId, EventStorageBytes)],
        ) -> anyhow::Result<()> {
            let records = events
                .iter()
                .map(|(event_id, bytes)| {
                    Ok(LocalFolderEventWrite {
                        event_id: event_id.as_str().to_owned(),
                        content: String::from_utf8(bytes.as_ref().to_vec())?,
                    })
                })
                .collect::<anyhow::Result<Vec<_>>>()?;
            self.open_folder(handle_id)
                .await?
                .write_events(&PlacedNamespace::keyring_log(keyring_id.clone()), &records)
                .await?;
            Ok(())
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen_test::wasm_bindgen_test;

    struct PermissionFixture {
        handle: Object,
        calls: Rc<RefCell<Vec<String>>>,
        callbacks: Vec<Closure<dyn FnMut(Object) -> Promise>>,
    }
    struct PermissionResponse<'a> {
        method: &'a str,
        value: Object,
    }

    impl PermissionFixture {
        fn new() -> Self {
            Self {
                handle: Object::new(),
                calls: Rc::new(RefCell::new(Vec::new())),
                callbacks: Vec::new(),
            }
        }
        fn responds(&mut self, response: PermissionResponse<'_>) -> Result<(), NookError> {
            let PermissionResponse { method, value } = response;
            let calls = Rc::clone(&self.calls);
            let name = method.to_owned();
            let callback = Closure::<dyn FnMut(Object) -> Promise>::new(move |_descriptor| {
                calls.borrow_mut().push(name.clone());
                Promise::resolve(&value).unchecked_into::<Promise>()
            });
            Reflect::set(&self.handle, &JsString::from(method), callback.as_ref()).map_err(
                |error| {
                    FolderFailure::from(error.unchecked_ref::<Object>())
                        .into_error("fixture method")
                },
            )?;
            self.callbacks.push(callback);
            Ok(())
        }
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn permission_observations_preserve_missing_non_string_and_request_behavior()
    -> anyhow::Result<()> {
        let missing = PermissionFixture::new();
        FolderObject::from(&missing.handle)
            .observe_write_permission()
            .await?;
        for value in [Object::new(), JsString::from("granted").unchecked_into()] {
            let mut fixture = PermissionFixture::new();
            fixture.responds(PermissionResponse {
                method: "queryPermission",
                value,
            })?;
            FolderObject::from(&fixture.handle)
                .observe_write_permission()
                .await?;
            assert_eq!(*fixture.calls.borrow(), ["queryPermission"]);
        }
        let mut fixture = PermissionFixture::new();
        fixture.responds(PermissionResponse {
            method: "queryPermission",
            value: JsString::from("prompt").unchecked_into(),
        })?;
        match FolderObject::from(&fixture.handle)
            .observe_write_permission()
            .await
        {
            Err(NookError::Database(message)) => {
                assert_eq!(message, "Folder permission was not granted.");
            }
            Err(error) => return Err(error.into()),
            Ok(()) => anyhow::bail!("missing request must reject prompted permission"),
        }
        fixture.calls.borrow_mut().clear();
        fixture.responds(PermissionResponse {
            method: "requestPermission",
            value: JsString::from("granted").unchecked_into(),
        })?;
        FolderObject::from(&fixture.handle)
            .observe_write_permission()
            .await?;
        assert_eq!(
            *fixture.calls.borrow(),
            ["queryPermission", "requestPermission"]
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn denied_permission_and_non_callable_methods_keep_exact_errors() -> anyhow::Result<()> {
        let mut fixture = PermissionFixture::new();
        for method in ["queryPermission", "requestPermission"] {
            fixture.responds(PermissionResponse {
                method,
                value: JsString::from("denied").unchecked_into(),
            })?;
        }
        match FolderObject::from(&fixture.handle)
            .observe_write_permission()
            .await
        {
            Err(NookError::Database(message)) => {
                assert_eq!(message, "Folder permission was not granted.");
            }
            Err(error) => return Err(error.into()),
            Ok(()) => anyhow::bail!("denied permission must reject"),
        }
        Reflect::set(
            &fixture.handle,
            &JsString::from("queryPermission"),
            &JsString::from("not callable"),
        )
        .map_err(|error| {
            FolderFailure::from(error.unchecked_ref::<Object>()).into_error("fixture query")
        })?;
        match FolderObject::from(&fixture.handle)
            .observe_write_permission()
            .await
        {
            Err(NookError::Database(message)) => {
                assert_eq!(message, "queryPermission is not a function.");
            }
            Err(error) => return Err(error.into()),
            Ok(()) => anyhow::bail!("non-callable permission method must reject"),
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn registry_only_reopens_committed_handles_after_failed_writes() -> anyhow::Result<()> {
        let registry = LocalFolderHandles {
            memory: Rc::new(RefCell::new(HashMap::new())),
        };
        let handle_id = "folder_registry_fixture";
        registry
            .store(FolderRegistration {
                handle_id,
                handle: Object::new(),
            })
            .await?;
        registry.remove(" ".to_owned()).await?;
        assert!(registry.memory.borrow().contains_key(handle_id));
        registry.memory.borrow_mut().clear();
        assert!(matches!(
            registry.load(handle_id).await?,
            SavedFolderHandle::Registered(_)
        ));
        registry.remove(handle_id.to_owned()).await?;
        assert!(matches!(
            registry.load(handle_id).await?,
            SavedFolderHandle::Unregistered
        ));
        let mut uncloneable = PermissionFixture::new();
        uncloneable.responds(PermissionResponse {
            method: "queryPermission",
            value: Object::new(),
        })?;
        let unregistered = "folder_failed_registration";
        let original = Object::new();
        Reflect::set(
            &original,
            &JsString::from("name"),
            &JsString::from("original"),
        )
        .map_err(|error| {
            FolderFailure::from(error.unchecked_ref::<Object>()).into_error("fixture name")
        })?;
        registry
            .store(FolderRegistration {
                handle_id,
                handle: original,
            })
            .await?;
        for target in [unregistered, handle_id] {
            match registry
                .store(FolderRegistration {
                    handle_id: target,
                    handle: uncloneable.handle.clone(),
                })
                .await
            {
                Err(NookError::IndexedDb(message)) => {
                    assert!(message.starts_with("Local folder handle put error:"));
                }
                Err(error) => return Err(error.into()),
                Ok(()) => anyhow::bail!("a function-bearing object must not be structured-cloned"),
            }
        }
        assert!(!registry.memory.borrow().contains_key(unregistered));
        assert!(registry.memory.borrow().contains_key(handle_id));
        let restarted = LocalFolderHandles {
            memory: Rc::new(RefCell::new(HashMap::new())),
        };
        for current in [&registry, &restarted] {
            assert!(matches!(
                current.load(unregistered).await?,
                SavedFolderHandle::Unregistered
            ));
            let reopened = current.open_folder(handle_id).await?;
            assert_eq!(
                FolderObject::from(&reopened.root)
                    .property("name")?
                    .as_string()
                    .as_deref(),
                Some("original")
            );
        }
        registry.clear().await?;
        assert!(registry.memory.borrow().is_empty());
        assert!(matches!(
            registry.load(handle_id).await?,
            SavedFolderHandle::Unregistered
        ));
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    fn browser_boundary_helpers_preserve_error_and_option_shapes() -> anyhow::Result<()> {
        let navigator = Object::new();
        assert!(matches!(
            NookLocalFolderConfig::picker_failure(&navigator),
            NookError::Browser(BrowserFailure::LocalFolderUnavailable)
        ));
        Reflect::set(
            &navigator,
            &JsString::from("webdriver"),
            &Boolean::from(true),
        )
        .map_err(|_| anyhow::anyhow!("fixture navigator"))?;
        assert!(matches!(
            NookLocalFolderConfig::picker_failure(&navigator),
            NookError::Browser(BrowserFailure::LocalFolderAutomationUnavailable)
        ));
        let string_error = JsString::from("permission denied");
        assert_eq!(
            FolderFailure::from(string_error.unchecked_ref::<Object>())
                .into_error("query failed")
                .to_string(),
            "Database error: query failed: permission denied"
        );
        let object = Object::new();
        Reflect::set(
            &object,
            &JsString::from("message"),
            &JsString::from("bad handle"),
        )
        .map_err(|error| {
            FolderFailure::from(error.unchecked_ref::<Object>()).into_error("fixture")
        })?;
        assert_eq!(
            FolderFailure::from(&object).into_error("open").to_string(),
            "Database error: open: bad handle"
        );

        for (lookup, expected) in [(ChildLookup::Existing, false), (ChildLookup::Create, true)] {
            let options = Object::try_from(lookup)?;
            assert_eq!(
                Reflect::get(&options, &JsString::from("create"))
                    .map_err(|error| {
                        FolderFailure::from(error.unchecked_ref::<Object>())
                            .into_error("Could not read options object")
                    })?
                    .as_bool()
                    .unwrap_or_default(),
                expected
            );
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    fn folder_method_rejects_missing_and_non_callable_properties() -> anyhow::Result<()> {
        let object = Object::new();
        assert!(matches!(
            FolderObject::from(&object).method("missing"),
            Ok(FolderMethod::Unsupported)
        ));
        Reflect::set(
            &object,
            &JsString::from("not_callable"),
            &JsString::from("value"),
        )
        .map_err(|error| {
            FolderFailure::from(error.unchecked_ref::<Object>()).into_error("fixture")
        })?;
        assert!(matches!(
            FolderObject::from(&object).method("not_callable"),
            Err(NookError::Database(message)) if message == "not_callable is not a function."
        ));
        Ok(())
    }
}
