#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

//! Handle registry and bound browser operations for local-folder transport.
use super::NookLocalFolderConfig;
use crate::storage::provider_request::store::HandleOperation;
use crate::storage::provider_request::{
    ProviderOperationError,
    folder::{FolderFailure, FolderMember, FolderOperation, PickerFailure},
};
mod permission;
use crate::NookDatabase;
use crate::NookError;
use js_sys::{Boolean, Date, Function, JsString, Math, Object, Promise, Reflect};
use nook_core::BrowserFailure;
pub(crate) use permission::OpenedLocalFolder;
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
    folder: OpenedLocalFolder,
}

struct FolderInvocation<'a> {
    function: Function,
    call: FolderCallArgument<'a>,
}

/// An observed browser object, without a permission or authenticity claim.
#[derive(derive_more::From)]
pub(super) struct FolderObject<'a> {
    pub(super) object: &'a Object,
}
#[derive(Clone, Copy)]
pub(super) struct FolderCallArgument<'a> {
    pub(super) name: FolderMember,
    pub(super) argument: &'a Object,
}
pub(super) struct FolderPromise {
    pub(super) value: Object,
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
impl FolderObject<'_> {
    pub(super) fn property(&self, member: FolderMember) -> Result<Object, NookError> {
        let property = match member {
            FolderMember::Close => "close",
            FolderMember::CreateWritable => "createWritable",
            FolderMember::Done => "done",
            FolderMember::Entries => "entries",
            FolderMember::GetDirectoryHandle => "getDirectoryHandle",
            FolderMember::GetFile => "getFile",
            FolderMember::GetFileHandle => "getFileHandle",
            FolderMember::Handle => "handle",
            FolderMember::Kind => "kind",
            FolderMember::Name => "name",
            FolderMember::QueryPermission => "queryPermission",
            FolderMember::RemoveEntry => "removeEntry",
            FolderMember::RequestPermission => "requestPermission",
            FolderMember::ShowDirectoryPicker => "showDirectoryPicker",
            FolderMember::Value => "value",
            FolderMember::Values => "values",
            FolderMember::Write => "write",
        };
        Reflect::get(self.object, &JsString::from(property))
            .map(JsCast::unchecked_into)
            .map_err(|e| {
                FolderFailure::from(e.unchecked_ref::<Object>())
                    .into_error(FolderOperation::Read(member))
            })
    }
}

impl FolderObject<'_> {
    pub(super) fn method(&self, name: FolderMember) -> Result<FolderMethod, NookError> {
        let target = self.object;
        let value = FolderObject::from(target).property(name)?;
        if value.is_undefined() || value.is_null() {
            return Ok(FolderMethod::Unsupported);
        }
        value
            .dyn_ref::<Function>()
            .cloned()
            .map(FolderMethod::Callable)
            .ok_or_else(|| NookError::Database(format!("{name} is not a function.")))
    }
}

impl FolderPromise {
    pub(super) async fn resolve(self, member: FolderMember) -> Result<Object, NookError> {
        let value = self.value;
        let promise: Promise = value.unchecked_into();
        JsFuture::from(promise)
            .await
            .map(JsCast::unchecked_into)
            .map_err(|e| {
                FolderFailure::from(e.unchecked_ref::<Object>())
                    .into_error(FolderOperation::Rejected(member))
            })
    }
}

impl FolderObject<'_> {
    pub(super) async fn call(&self, name: FolderMember) -> Result<Object, NookError> {
        let target = self.object;
        let FolderMethod::Callable(function) = FolderObject::from(target).method(name)? else {
            return Err(NookError::Database(format!("{name} is missing.")));
        };
        let promise = function
            .call0(target)
            .map(JsCast::unchecked_into)
            .map_err(|e| {
                FolderFailure::from(e.unchecked_ref::<Object>())
                    .into_error(FolderOperation::Call(name))
            })?;
        FolderPromise { value: promise }.resolve(name).await
    }
}

impl FolderObject<'_> {
    pub(super) async fn call_with(
        &self,
        call: FolderCallArgument<'_>,
    ) -> Result<Object, NookError> {
        let FolderMethod::Callable(function) = self.method(call.name)? else {
            return Err(NookError::Database(format!("{} is missing.", call.name)));
        };
        self.invoke(FolderInvocation { function, call }).await
    }

    async fn invoke(&self, invocation: FolderInvocation<'_>) -> Result<Object, NookError> {
        let FolderInvocation {
            function,
            call: FolderCallArgument { name, argument },
        } = invocation;
        let promise = function
            .call1(self.object, argument)
            .map(JsCast::unchecked_into)
            .map_err(|e| {
                FolderFailure::from(e.unchecked_ref::<Object>())
                    .into_error(FolderOperation::Call(name))
            })?;
        FolderPromise { value: promise }.resolve(name).await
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
                .into_error(FolderOperation::LookupOptions)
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
                .into_error(FolderOperation::PermissionDescriptor)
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
            .map_err(|error| HandleOperation::Open.failed(error))
    }
}

impl LocalFolderHandles {
    pub(crate) async fn clear(&self) -> Result<(), NookError> {
        let rexie = Self::open_database().await?;
        let transaction = rexie
            .transaction(&[STORE_NAME], TransactionMode::ReadWrite)
            .map_err(|error| HandleOperation::ClearTransaction.failed(error))?;
        transaction
            .store(STORE_NAME)
            .map_err(|error| HandleOperation::ClearStore.failed(error))?
            .clear()
            .await
            .map_err(|error| HandleOperation::Clear.failed(error))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| HandleOperation::ClearFinish.failed(error))?;
        self.memory.borrow_mut().clear();
        Ok(())
    }
}

impl LocalFolderHandles {
    async fn store(&self, registration: FolderRegistration<'_>) -> Result<(), NookError> {
        let FolderRegistration { handle_id, folder } = registration;
        let FolderObject { object: handle } = FolderObject::from(&folder);
        let rexie = Self::open_database().await?;
        let transaction = rexie
            .transaction(&[STORE_NAME], TransactionMode::ReadWrite)
            .map_err(|error| HandleOperation::Transaction.failed(error))?;
        let store = transaction
            .store(STORE_NAME)
            .map_err(|error| HandleOperation::Store.failed(error))?;
        let row = Object::new();
        Reflect::set(&row, &JsString::from("id"), &JsString::from(handle_id)).map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>()).into_error(FolderOperation::StoreId)
        })?;
        Reflect::set(&row, &JsString::from("handle"), handle).map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>())
                .into_error(FolderOperation::StoreHandle)
        })?;
        store
            .put(&row, None)
            .await
            .map_err(|error| HandleOperation::Write.failed(error))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| HandleOperation::Finish.failed(error))?;
        self.memory
            .borrow_mut()
            .insert(handle_id.to_owned(), handle.clone());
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
            .map_err(|error| HandleOperation::Transaction.failed(error))?;
        let store = transaction
            .store(STORE_NAME)
            .map_err(|error| HandleOperation::Store.failed(error))?;
        let key = JsString::from(handle_id);
        let row = store
            .get(key.into())
            .await
            .map_err(|error| HandleOperation::Read.failed(error))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| HandleOperation::Finish.failed(error))?;

        let Some(row) = row.filter(|value| !value.is_undefined() && !value.is_null()) else {
            return Ok(SavedFolderHandle::Unregistered);
        };
        let row: Object = row.unchecked_into();
        let handle = FolderObject::from(&row).property(FolderMember::Handle)?;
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
            .map_err(|error| HandleOperation::Transaction.failed(error))?;
        let store = transaction
            .store(STORE_NAME)
            .map_err(|error| HandleOperation::Store.failed(error))?;
        store
            .delete(JsString::from(handle_id.as_str()).into())
            .await
            .map_err(|error| HandleOperation::Delete.failed(error))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| HandleOperation::Finish.failed(error))?;
        self.memory.borrow_mut().remove(&handle_id);
        Ok(())
    }
}

impl NookLocalFolderConfig {
    #[must_use]
    pub(crate) fn is_supported() -> bool {
        web_sys::window().is_some_and(|window| {
            matches!(
                FolderObject::from(&Object::from(window)).method(FolderMember::ShowDirectoryPicker),
                Ok(FolderMethod::Callable(_))
            )
        })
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
    fn picker_failure(navigator: &Object, source: PickerFailure) -> NookError {
        let (guidance, automation_probe) =
            match Reflect::get(navigator, &JsString::from("webdriver")) {
                Ok(value) if value.as_bool() == Some(true) => {
                    (BrowserFailure::LocalFolderAutomationUnavailable, None)
                }
                Ok(_) => (BrowserFailure::LocalFolderUnavailable, None),
                Err(error) => (
                    BrowserFailure::LocalFolderUnavailable,
                    Some(FolderFailure::from(error.unchecked_ref::<Object>())),
                ),
            };
        ProviderOperationError::Picker {
            guidance,
            source,
            automation_probe,
        }
        .into()
    }

    pub(crate) async fn choose() -> Result<Self, NookError> {
        let window =
            web_sys::window().ok_or(NookError::Browser(BrowserFailure::LocalFolderUnsupported))?;
        let navigator = window.navigator();
        let window: Object = window.into();
        let FolderMethod::Callable(picker) =
            FolderObject::from(&window).method(FolderMember::ShowDirectoryPicker)?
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
                .into_error(FolderOperation::PickerOptions)
        })?;
        Reflect::set(
            &options,
            &JsString::from("mode"),
            &JsString::from("readwrite"),
        )
        .map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>())
                .into_error(FolderOperation::PickerOptions)
        })?;
        let selected = picker.call1(&window, &options).map_err(|error| {
            Self::picker_failure(
                &navigator,
                PickerFailure::Call(FolderFailure::from(error.unchecked_ref::<Object>())),
            )
        })?;
        let handle: Object = JsFuture::from(Promise::resolve(&selected))
            .await
            .map(JsCast::unchecked_into)
            .map_err(|error| {
                Self::picker_failure(
                    &navigator,
                    PickerFailure::Rejected(FolderFailure::from(error.unchecked_ref::<Object>())),
                )
            })?;
        let folder = OpenedLocalFolder::observe(handle).await?;
        let directory_name = FolderObject::from(&folder)
            .property(FolderMember::Name)?
            .as_string()
            .unwrap_or_default();
        let handle_id = Self::random_handle_id();
        LocalFolderHandles::current()
            .store(FolderRegistration {
                handle_id: &handle_id,
                folder,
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
        OpenedLocalFolder::observe(handle).await
    }
}

/// Folders for browser tests: the browser's private file system stands in
/// for a folder the person picked.
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod private_folders {
    use super::super::LocalFolderEventWrite;
    use super::{
        FolderFailure, FolderOperation, FolderRegistration, LocalFolderHandles, OpenedLocalFolder,
    };
    use js_sys::{Boolean, Function, JsString, Object, Promise, Reflect};
    use nook_core::{EventId, EventStorageBytes, KeyringId, PlacedNamespace};
    use wasm_bindgen::JsCast;
    use wasm_bindgen_futures::JsFuture;

    impl LocalFolderHandles {
        /// A folder named `handle_id` in the browser's private file system,
        /// registered under that id as if the person had picked it. The same id
        /// opens the same folder again.
        pub(crate) async fn register_private_folder(&self, handle_id: &str) -> anyhow::Result<()> {
            let fail = |error| {
                FolderFailure::from(JsCast::unchecked_ref::<Object>(&error))
                    .into_error(FolderOperation::Fixture)
            };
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
            let folder = OpenedLocalFolder::observe(handle).await?;
            self.store(FolderRegistration { handle_id, folder }).await?;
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
                .write_events(&PlacedNamespace::from(keyring_id.clone()), &records)
                .await?;
            Ok(())
        }
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::*;
    use std::error::Error;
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
                        .into_error(FolderOperation::Fixture)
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
        OpenedLocalFolder::observe(missing.handle.clone()).await?;
        for value in [Object::new(), JsString::from("granted").unchecked_into()] {
            let mut fixture = PermissionFixture::new();
            fixture.responds(PermissionResponse {
                method: "queryPermission",
                value,
            })?;
            OpenedLocalFolder::observe(fixture.handle.clone()).await?;
            assert_eq!(*fixture.calls.borrow(), ["queryPermission"]);
        }
        let mut fixture = PermissionFixture::new();
        fixture.responds(PermissionResponse {
            method: "queryPermission",
            value: JsString::from("prompt").unchecked_into(),
        })?;
        match OpenedLocalFolder::observe(fixture.handle.clone()).await {
            Err(NookError::Database(message)) => {
                assert_eq!(message, "Folder permission was not granted.");
            }
            Err(error) => return Err(error.into()),
            Ok(_) => anyhow::bail!("missing request must reject prompted permission"),
        }
        fixture.calls.borrow_mut().clear();
        fixture.responds(PermissionResponse {
            method: "requestPermission",
            value: JsString::from("granted").unchecked_into(),
        })?;
        OpenedLocalFolder::observe(fixture.handle.clone()).await?;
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
        match OpenedLocalFolder::observe(fixture.handle.clone()).await {
            Err(NookError::Database(message)) => {
                assert_eq!(message, "Folder permission was not granted.");
            }
            Err(error) => return Err(error.into()),
            Ok(_) => anyhow::bail!("denied permission must reject"),
        }
        Reflect::set(
            &fixture.handle,
            &JsString::from("queryPermission"),
            &JsString::from("not callable"),
        )
        .map_err(|error| {
            FolderFailure::from(error.unchecked_ref::<Object>())
                .into_error(FolderOperation::Fixture)
        })?;
        match OpenedLocalFolder::observe(fixture.handle.clone()).await {
            Err(NookError::Database(message)) => {
                assert_eq!(message, "queryPermission is not a function.");
            }
            Err(error) => return Err(error.into()),
            Ok(_) => anyhow::bail!("non-callable permission method must reject"),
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
                folder: OpenedLocalFolder::observe(Object::new()).await?,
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
            FolderFailure::from(error.unchecked_ref::<Object>())
                .into_error(FolderOperation::Fixture)
        })?;
        registry
            .store(FolderRegistration {
                handle_id,
                folder: OpenedLocalFolder::observe(original).await?,
            })
            .await?;
        for target in [unregistered, handle_id] {
            match registry
                .store(FolderRegistration {
                    handle_id: target,
                    folder: OpenedLocalFolder::observe(uncloneable.handle.clone()).await?,
                })
                .await
            {
                Err(error @ NookError::ProviderOperation(ProviderOperationError::Store(_))) => {
                    assert!(
                        error
                            .to_string()
                            .starts_with("IndexedDB error: Local folder handle put error")
                    );
                    assert_eq!(
                        nook_core::NookFailure::from(&error),
                        nook_core::NookFailure::LocalStore(
                            nook_core::LocalStoreFailure::Transaction
                        )
                    );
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
                FolderObject::from(&reopened)
                    .property(FolderMember::Name)?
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
        let failure = || {
            PickerFailure::Call(FolderFailure::from(
                &js_sys::TypeError::new("private picker data").unchecked_into::<Object>(),
            ))
        };
        let error = NookLocalFolderConfig::picker_failure(&navigator, failure());
        assert_eq!(
            nook_core::NookFailure::from(&error),
            nook_core::NookFailure::Browser(BrowserFailure::LocalFolderUnavailable)
        );
        assert!(!format!("{error:?}").contains("private picker data"));
        assert!(
            error
                .source()
                .and_then(Error::source)
                .and_then(Error::source)
                .is_some_and(|source| source.is::<FolderFailure>()
                    && source.to_string() == "JavaScript error (TypeError)")
        );
        Reflect::set(
            &navigator,
            &JsString::from("webdriver"),
            &Boolean::from(true),
        )
        .map_err(|error| {
            FolderFailure::from(error.unchecked_ref::<Object>())
                .into_error(FolderOperation::Fixture)
        })?;
        assert_eq!(
            nook_core::NookFailure::from(&NookLocalFolderConfig::picker_failure(
                &navigator,
                failure()
            )),
            nook_core::NookFailure::Browser(BrowserFailure::LocalFolderAutomationUnavailable)
        );
        let string_error = JsString::from("permission denied");
        assert_eq!(
            FolderFailure::from(string_error.unchecked_ref::<Object>())
                .into_error(FolderOperation::Rejected(FolderMember::QueryPermission))
                .to_string(),
            "Database error: queryPermission failed: JavaScript error"
        );
        let object = Object::new();
        Reflect::set(
            &object,
            &JsString::from("message"),
            &JsString::from("bad handle"),
        )
        .map_err(|error| {
            FolderFailure::from(error.unchecked_ref::<Object>())
                .into_error(FolderOperation::Fixture)
        })?;
        assert_eq!(
            FolderFailure::from(&object)
                .into_error(FolderOperation::Call(FolderMember::GetDirectoryHandle))
                .to_string(),
            "Database error: getDirectoryHandle call failed: JavaScript error"
        );

        for (lookup, expected) in [(ChildLookup::Existing, false), (ChildLookup::Create, true)] {
            let options: Object = lookup.try_into()?;
            assert_eq!(
                Reflect::get(&options, &JsString::from("create"))
                    .map_err(|error| {
                        FolderFailure::from(error.unchecked_ref::<Object>())
                            .into_error(FolderOperation::Fixture)
                    })?
                    .as_bool()
                    .unwrap_or_default(),
                expected
            );
        }
        Ok(())
    }
}
