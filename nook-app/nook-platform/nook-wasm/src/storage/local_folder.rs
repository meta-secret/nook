#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

//! Browser File System Access adapter for local-folder sync providers.
use crate::NookError;
use crate::storage::provider_request::{
    ProviderOperationError,
    folder::{FolderFailure, FolderMember, FolderOperation},
};
use gloo_file::{File, futures};
use js_sys::{Array, AsyncIterator, Function, JsString, Object, Promise, Reflect};
use nook_core::{
    EventFile, EventId, EventLogFolder, EventLogNamespaceKind, ExactKeyringSegment,
    KeyringSegmentError, LocalFolderHandleId, LocalFolderName, LocalFolderProvider,
    PlacedNamespace, StoreSegmentError, ValidationError,
};
use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::wasm_bindgen;
use wasm_bindgen_futures::JsFuture;
use web_sys::DomException;
mod handles;
pub(crate) use handles::{LocalFolderHandles, OpenedLocalFolder};
mod event_write;
pub(crate) use event_write::LocalFolderEventWrite;
mod vault_listing;
use handles::{ChildLookup, ChildLookupRequest, FolderMethod, FolderObject, FolderPromise};
pub(crate) use vault_listing::LocalFolderLocation;

#[wasm_bindgen]
#[derive(Clone)]
/// The public report exposes folder metadata, not a writable stream.
///
/// ```
/// use nook_wasm::NookLocalFolderConfig;
/// let name: fn(&NookLocalFolderConfig) -> String = NookLocalFolderConfig::directory_name;
/// let handle: fn(&NookLocalFolderConfig) -> String = NookLocalFolderConfig::handle_id;
/// ```
///
/// Callers cannot fabricate the result of folder selection.
///
/// ```compile_fail,E0451
/// use nook_wasm::NookLocalFolderConfig;
/// let fabricated = NookLocalFolderConfig {
///     directory_name: "folder".to_owned(), handle_id: "unobserved".to_owned(),
/// };
/// ```
///
/// Configuration metadata does not expose a stream completion operation.
///
/// ```compile_fail,E0599
/// use nook_wasm::NookLocalFolderConfig;
/// let close = |config: NookLocalFolderConfig| config.close();
/// ```
pub struct NookLocalFolderConfig {
    directory_name: String,
    handle_id: String,
}

#[wasm_bindgen]
impl NookLocalFolderConfig {
    #[wasm_bindgen(getter, js_name = directoryName)]
    #[must_use]
    pub fn directory_name(&self) -> String {
        self.directory_name.clone()
    }

    #[wasm_bindgen(getter, js_name = handleId)]
    #[must_use]
    pub fn handle_id(&self) -> String {
        self.handle_id.clone()
    }
}

impl TryFrom<&NookLocalFolderConfig> for LocalFolderProvider {
    type Error = ValidationError;

    // The chooser stays owned by JavaScript, while the draft owns its metadata.
    fn try_from(folder: &NookLocalFolderConfig) -> Result<Self, Self::Error> {
        Ok(Self {
            directory_name: LocalFolderName::from(folder.directory_name.clone()),
            handle_id: LocalFolderHandleId::try_from(folder.handle_id.clone())?,
        })
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
impl NookLocalFolderConfig {
    /// A chooser answer for tests that cannot open the browser's picker.
    pub(crate) fn fixture(directory_name: &str, handle_id: &str) -> Self {
        Self {
            directory_name: directory_name.to_owned(),
            handle_id: handle_id.to_owned(),
        }
    }
}

pub(crate) struct LocalFolderEventFile {
    pub event_id: String,
    pub content: String,
}

struct FolderChild {
    name: String,
    handle: Object,
}

struct FolderEventEntry {
    event_id: EventId,
    handle: Object,
}
#[derive(Clone, Copy, PartialEq, Eq, strum::EnumString)]
#[strum(serialize_all = "lowercase")]
enum FolderEntryKind {
    File,
    Directory,
}

struct LocalFolderEventName<'a> {
    file: nook_core::EventFileName<'a>,
}

struct FileLookup<'a> {
    dir: &'a Object,
    lookup: ChildLookup,
}

struct ChildOpen<'a> {
    parent: &'a Object,
    member: FolderMember,
    function: Function,
    name: &'a JsString,
    options: Object,
}

enum ChildHandle {
    Missing,
    Opened(Object),
}

impl ChildLookup {
    /// Only a browser `NotFoundError` on a non-creating lookup proves absence.
    /// Propagate other failures before any retry could overwrite an event.
    async fn open(self, request: ChildOpen<'_>) -> Result<ChildHandle, NookError> {
        let ChildOpen {
            parent,
            member,
            function,
            name,
            options,
        } = request;
        let (operation, error) = match function.call2(parent, name, &options) {
            Err(error) => (FolderOperation::Call(member), error),
            Ok(promise) => match JsFuture::from(promise.unchecked_into::<Promise>()).await {
                Ok(handle) => return Ok(ChildHandle::Opened(handle.unchecked_into())),
                Err(error) => (FolderOperation::Rejected(member), error),
            },
        };
        if let Self::Existing = self {
            // Get the native accessor from a fresh DOMException. Calling it directly
            // checks the receiver's brand and bypasses any shadowing name getter.
            let native_name = DomException::new()
                .and_then(|sample| Reflect::get_prototype_of(&sample))
                .and_then(|prototype| {
                    Reflect::get_own_property_descriptor(&prototype, &JsString::from("name"))
                })
                .and_then(|descriptor| Reflect::get(&descriptor, &JsString::from("get")))
                .and_then(JsCast::dyn_into::<Function>)
                .and_then(|getter| getter.call0(&error));
            if matches!(native_name, Ok(name) if name == "NotFoundError") {
                return Ok(ChildHandle::Missing);
            }
        }
        Err(FolderFailure::from(error.unchecked_ref::<Object>()).into_error(operation))
    }
}

enum FolderDirectory {
    Unavailable,
    Opened(Object),
}
enum FolderFile {
    Unavailable,
    Opened(Object),
}
impl FolderObject<'_> {
    async fn child_directory(
        &self,
        request: ChildLookupRequest<'_>,
    ) -> Result<FolderDirectory, NookError> {
        let parent = self.object;
        let ChildLookupRequest { name, lookup } = request;
        let options: Object = lookup.try_into()?;
        let FolderMethod::Callable(function) =
            FolderObject::from(parent).method(FolderMember::GetDirectoryHandle)?
        else {
            return Err(NookError::Database(
                "Local folder handle cannot open subdirectories.".to_owned(),
            ));
        };
        match lookup
            .open(ChildOpen {
                parent,
                member: FolderMember::GetDirectoryHandle,
                function,
                name: &JsString::from(name),
                options,
            })
            .await?
        {
            ChildHandle::Opened(handle) => Ok(FolderDirectory::Opened(handle)),
            ChildHandle::Missing => Ok(FolderDirectory::Unavailable),
        }
    }
}

impl FolderObject<'_> {
    async fn event_directory(
        &self,
        placed: &nook_core::PlacedNamespace,
        lookup: ChildLookup,
    ) -> Result<FolderDirectory, NookError> {
        let root = self.object;
        let mut current = FolderDirectory::Opened(root.clone());
        let path = placed.root();
        for part in path.split('/') {
            let FolderDirectory::Opened(parent) = current else {
                return Ok(FolderDirectory::Unavailable);
            };
            current = FolderObject::from(&parent)
                .child_directory(ChildLookupRequest { name: part, lookup })
                .await?;
        }
        Ok(current)
    }
}

impl FolderObject<'_> {
    async fn iterator_values(&self, method_name: FolderMember) -> Result<Vec<Object>, NookError> {
        let target = self.object;
        let FolderMethod::Callable(function) = FolderObject::from(target).method(method_name)?
        else {
            return Ok(Vec::new());
        };
        let iterator_value = function.call0(target).map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>())
                .into_error(FolderOperation::Call(method_name))
        })?;
        let iterator: AsyncIterator<Object> = iterator_value.unchecked_into();
        let mut values = Vec::new();
        loop {
            let next = JsFuture::from(iterator.next().map_err(|e| {
                FolderFailure::from(e.unchecked_ref::<Object>())
                    .into_error(FolderOperation::IteratorNext)
            })?)
            .await
            .map_err(|e| {
                FolderFailure::from(e.unchecked_ref::<Object>())
                    .into_error(FolderOperation::IteratorRejected)
            })?;
            let next: Object = next.unchecked_into();
            let done = FolderObject::from(&next)
                .property(FolderMember::Done)?
                .as_bool()
                .unwrap_or(false);
            if done {
                break;
            }
            values.push(FolderObject::from(&next).property(FolderMember::Value)?);
        }
        Ok(values)
    }
}

impl FolderObject<'_> {
    /// Every child of this directory with its name: `entries()` where the
    /// handle offers it, else `values()` with each handle's own name.
    async fn named_children(&self) -> Result<Vec<FolderChild>, NookError> {
        let dir = self.object;
        let mut children = Vec::new();
        if matches!(
            FolderObject::from(dir).method(FolderMember::Entries)?,
            FolderMethod::Callable(_)
        ) {
            for value in FolderObject::from(dir)
                .iterator_values(FolderMember::Entries)
                .await?
            {
                let array = Array::from(&value);
                let name = array.get(0).as_string().unwrap_or_default();
                children.push(FolderChild {
                    name,
                    handle: array.get(1).unchecked_into(),
                });
            }
            return Ok(children);
        }
        for handle in FolderObject::from(dir)
            .iterator_values(FolderMember::Values)
            .await?
        {
            let name = FolderObject::from(&handle)
                .property(FolderMember::Name)?
                .as_string()
                .unwrap_or_default();
            children.push(FolderChild { name, handle });
        }
        Ok(children)
    }

    async fn event_entries(&self) -> Result<Vec<FolderEventEntry>, NookError> {
        let mut entries = Vec::new();
        for child in self.named_children().await? {
            if let NamedFolderChild::Event(entry) = child.classify()? {
                entries.push(entry);
            }
        }
        Ok(entries)
    }

    /// Names of the subdirectories directly inside this directory.
    async fn directory_names(&self) -> Result<Vec<String>, NookError> {
        let mut names = Vec::new();
        for child in self.named_children().await? {
            if let NamedFolderChild::Directory(name) = child.classify()? {
                names.push(name);
            }
        }
        Ok(names)
    }
}

enum NamedFolderChild {
    Event(FolderEventEntry),
    Directory(String),
    Unrelated,
}

impl FolderChild {
    fn classify(self) -> Result<NamedFolderChild, NookError> {
        let kind = FolderObject::from(&self.handle).property(FolderMember::Kind)?;
        Ok(match kind.as_string().map(|value| value.parse()) {
            Some(Ok(FolderEntryKind::Directory)) if !self.name.is_empty() => {
                NamedFolderChild::Directory(self.name)
            }
            Some(Ok(FolderEntryKind::File)) => match EventFile::from(self.name.as_str()) {
                EventFile::Event(event_id) => NamedFolderChild::Event(FolderEventEntry {
                    event_id,
                    handle: self.handle,
                }),
                EventFile::Other | EventFile::InvalidDigest(_) => NamedFolderChild::Unrelated,
            },
            None | Some(Err(_) | Ok(FolderEntryKind::Directory)) => NamedFolderChild::Unrelated,
        })
    }
}

impl FolderObject<'_> {
    async fn read_text(&self) -> Result<String, NookError> {
        let file_handle = self.object;
        let file = FolderObject::from(file_handle)
            .call(FolderMember::GetFile)
            .await?;
        let web_file = file.dyn_ref::<web_sys::File>().cloned().ok_or_else(|| {
            NookError::Database("Local folder handle did not return a File.".to_owned())
        })?;
        let gloo_file = File::from(web_file);
        futures::read_as_text(&gloo_file)
            .await
            .map_err(|source| ProviderOperationError::FileRead(source.into()).into())
    }
}

impl LocalFolderEventName<'_> {
    fn creation_failure(&self) -> NookError {
        NookError::Database(format!("Could not create backup event file: {}", self.file))
    }

    async fn open_at(&self, request: FileLookup<'_>) -> Result<FolderFile, NookError> {
        let FileLookup {
            dir: parent,
            lookup,
        } = request;
        let options: Object = lookup.try_into()?;
        let FolderMethod::Callable(function) =
            FolderObject::from(parent).method(FolderMember::GetFileHandle)?
        else {
            return Err(NookError::Database(
                "Local folder handle cannot open files.".to_owned(),
            ));
        };
        let name = serde_wasm_bindgen::to_value(&self.file)
            .map_err(|error| ProviderOperationError::FolderName(error.into()))?;
        match lookup
            .open(ChildOpen {
                parent,
                member: FolderMember::GetFileHandle,
                function,
                name: name.unchecked_ref::<JsString>(),
                options,
            })
            .await?
        {
            ChildHandle::Opened(handle) => Ok(FolderFile::Opened(handle)),
            ChildHandle::Missing => Ok(FolderFile::Unavailable),
        }
    }
}

impl<'a> From<&'a EventId> for LocalFolderEventName<'a> {
    fn from(event_id: &'a EventId) -> Self {
        Self {
            file: event_id.into(),
        }
    }
}

struct LocalKeyringFolder {
    keyring: ExactKeyringSegment,
    kind: EventLogNamespaceKind,
}

impl LocalKeyringFolder {
    fn namespaces(self, names: Vec<String>) -> Vec<PlacedNamespace> {
        let mut namespaces = Vec::new();
        for name in names {
            let child = match EventLogFolder::try_from(name.as_str()) {
                Ok(child) => child,
                Err(StoreSegmentError::Invalid(_) | StoreSegmentError::Noncanonical) => continue,
            };
            let namespace = self.keyring.clone().place(child);
            match EventLogNamespaceKind::from(namespace.location()) {
                kind if kind == self.kind => namespaces.push(namespace),
                EventLogNamespaceKind::Keyring | EventLogNamespaceKind::Vault => {}
            }
        }
        namespaces
    }
}

impl OpenedLocalFolder {
    pub(crate) async fn read_events(
        &self,
        placed: &nook_core::PlacedNamespace,
    ) -> Result<Vec<LocalFolderEventFile>, NookError> {
        let FolderDirectory::Opened(dir) = FolderObject::from(self)
            .event_directory(placed, ChildLookup::Existing)
            .await?
        else {
            return Ok(Vec::new());
        };
        let mut records = Vec::new();
        for FolderEventEntry {
            event_id,
            handle: file_handle,
        } in FolderObject::from(&dir).event_entries().await?
        {
            records.push(LocalFolderEventFile {
                event_id: event_id.as_str().to_owned(),
                content: FolderObject::from(&file_handle).read_text().await?,
            });
        }
        records.sort_by(|left, right| left.event_id.cmp(&right.event_id));
        Ok(records)
    }
    /// How many event files one namespace holds, without reading them.
    pub(crate) async fn count_events(
        &self,
        placed: &nook_core::PlacedNamespace,
    ) -> Result<usize, NookError> {
        let FolderDirectory::Opened(dir) = FolderObject::from(self)
            .event_directory(placed, ChildLookup::Existing)
            .await?
        else {
            return Ok(0);
        };
        Ok(FolderObject::from(&dir).event_entries().await?.len())
    }

    /// Where this folder already holds one log: a keyring log in its own
    /// folder, a vault in the keyring folder that files it.
    pub(crate) async fn placement(
        &self,
        location: &nook_core::EventLogLocation,
    ) -> Result<nook_core::VaultPlacement, NookError> {
        match location {
            nook_core::EventLogLocation::Keyring(keyring) => Ok(nook_core::VaultPlacement::Filed(
                nook_core::PlacedNamespace::from(keyring.clone()),
            )),
            nook_core::EventLogLocation::Vault(store_id) => Ok(nook_core::VaultPlacement::of(
                store_id,
                self.list_namespaces(nook_core::EventLogNamespaceKind::Vault)
                    .await?,
            )?),
        }
    }

    /// Every namespace of one kind written to this folder, each in the
    /// keyring folder that files it.
    pub(crate) async fn list_namespaces(
        &self,
        kind: nook_core::EventLogNamespaceKind,
    ) -> Result<Vec<nook_core::PlacedNamespace>, NookError> {
        let FolderDirectory::Opened(provider_root) = FolderObject::from(self)
            .child_directory(ChildLookupRequest {
                name: nook_core::PROVIDER_ROOT_DIR,
                lookup: ChildLookup::Existing,
            })
            .await?
        else {
            return Ok(Vec::new());
        };
        let mut placed = Vec::new();
        for keyring in FolderObject::from(&provider_root).directory_names().await? {
            let FolderDirectory::Opened(keyring_dir) = FolderObject::from(&provider_root)
                .child_directory(ChildLookupRequest {
                    name: &keyring,
                    lookup: ChildLookup::Existing,
                })
                .await?
            else {
                continue;
            };
            let names = FolderObject::from(&keyring_dir).directory_names().await?;
            let keyring = match ExactKeyringSegment::try_from(keyring.as_str()) {
                Ok(segment) => segment,
                Err(KeyringSegmentError::Invalid(_) | KeyringSegmentError::Noncanonical) => {
                    continue;
                }
            };
            placed.extend(LocalKeyringFolder { keyring, kind }.namespaces(names));
        }
        placed.sort();
        Ok(placed)
    }

    /// Delete one namespace's directory with every event in it (a vault
    /// deleted everywhere). Its root ends in `<name>/events`; `<name>` goes.
    /// Nothing to do when it was never written here.
    pub(crate) async fn delete_namespace(
        &self,
        placed: &nook_core::PlacedNamespace,
    ) -> Result<(), NookError> {
        let root = placed.root();
        let parts = root.split('/').collect::<Vec<_>>();
        let [parents @ .., name, _events] = parts.as_slice() else {
            return Err(NookError::Database(format!(
                "Namespace root {root} has no directory to delete."
            )));
        };
        let mut current = FolderDirectory::Opened(FolderObject::from(self).object.clone());
        for part in parents {
            let FolderDirectory::Opened(parent) = current else {
                return Ok(());
            };
            current = FolderObject::from(&parent)
                .child_directory(ChildLookupRequest {
                    name: part,
                    lookup: ChildLookup::Existing,
                })
                .await?;
        }
        let FolderDirectory::Opened(parent) = current else {
            return Ok(());
        };
        if let FolderDirectory::Unavailable = FolderObject::from(&parent)
            .child_directory(ChildLookupRequest {
                name,
                lookup: ChildLookup::Existing,
            })
            .await?
        {
            return Ok(());
        }
        let FolderMethod::Callable(function) =
            FolderObject::from(&parent).method(FolderMember::RemoveEntry)?
        else {
            return Err(NookError::Database(
                "Local folder handle cannot remove entries.".to_owned(),
            ));
        };
        let options = Object::new();
        Reflect::set(
            &options,
            &JsString::from("recursive"),
            &js_sys::Boolean::from(true),
        )
        .map_err(|e| {
            FolderFailure::from(e.unchecked_ref::<Object>())
                .into_error(FolderOperation::RemovalOptions)
        })?;
        let promise = function
            .call2(&parent, &JsString::from(*name), &options)
            .map_err(|e| {
                FolderFailure::from(e.unchecked_ref::<Object>())
                    .into_error(FolderOperation::Call(FolderMember::RemoveEntry))
            })?;
        FolderPromise {
            value: promise.unchecked_into(),
        }
        .resolve(FolderMember::RemoveEntry)
        .await?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod tests {
    use super::event_write::tests::{EventFixture, StreamOutcome, fixture_location};
    use super::*;
    use js_sys::Boolean;
    use std::cell::Cell;
    use wasm_bindgen::closure::Closure;
    use wasm_bindgen_test::wasm_bindgen_test;

    #[wasm_bindgen_test]
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            unowned_function,
            reason = "framework boundary: wasm-bindgen-test browser test entrypoint"
        )
    )]
    async fn absent_directory_remains_empty_and_missing_methods_remain_errors() -> anyhow::Result<()>
    {
        let directory = Object::new();
        let missing = EventFixture::missing()?;
        let reject = Closure::<dyn FnMut(Object, Object) -> Promise>::new(move |_, _| {
            Promise::reject(&missing)
        });
        Reflect::set(
            &directory,
            &JsString::from("getDirectoryHandle"),
            reject.as_ref(),
        )
        .map_err(|error| {
            FolderFailure::from(error.unchecked_ref::<Object>())
                .into_error(FolderOperation::Fixture)
        })?;
        let folder = OpenedLocalFolder::observe(directory).await?;
        let placed = fixture_location()?;
        assert!(folder.read_events(&placed).await?.is_empty());
        assert_eq!(folder.count_events(&placed).await?, 0);
        folder.delete_namespace(&placed).await?;
        match folder.write_events(&placed, &[]).await {
            Err(error @ NookError::ProviderOperation(ProviderOperationError::Folder { .. })) => {
                assert!(!format!("{error:?}").contains("private filename"));
                assert_eq!(
                    error.to_string(),
                    "Database error: getDirectoryHandle failed: JavaScript error"
                );
            }
            Err(error) => return Err(error.into()),
            Ok(()) => anyhow::bail!("a missing entry must not disguise failed creation"),
        }
        match OpenedLocalFolder::observe(Object::new())
            .await?
            .read_events(&fixture_location()?)
            .await
        {
            Err(NookError::Database(message)) => {
                assert_eq!(message, "Local folder handle cannot open subdirectories.");
            }
            Err(error) => return Err(error.into()),
            Ok(_) => anyhow::bail!("missing directory method must reject"),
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
    async fn denied_directory_cannot_look_empty_or_already_deleted() -> anyhow::Result<()> {
        let placed = fixture_location()?;
        for (call, expected) in [
            (
                "throw new DOMException('private filename', 'NotAllowedError');",
                "getDirectoryHandle call failed",
            ),
            (
                "return Promise.reject(new DOMException('private filename', 'NotAllowedError'));",
                "getDirectoryHandle failed",
            ),
            (
                "return Promise.reject({ name: 'NotFoundError', message: 'private filename' });",
                "getDirectoryHandle failed",
            ),
        ] {
            let directory = Object::new();
            Reflect::set(
                &directory,
                &JsString::from("getDirectoryHandle"),
                &Function::new_no_args(call),
            )
            .map_err(|error| {
                FolderFailure::from(error.unchecked_ref::<Object>())
                    .into_error(FolderOperation::Fixture)
            })?;
            let folder = OpenedLocalFolder::observe(directory).await?;
            for result in [
                folder.read_events(&placed).await.map(drop),
                folder.count_events(&placed).await.map(|_| ()),
                folder.delete_namespace(&placed).await,
                folder.write_events(&placed, &[]).await,
            ] {
                let Err(
                    error @ NookError::ProviderOperation(ProviderOperationError::Folder { .. }),
                ) = result
                else {
                    anyhow::bail!("a refused directory lookup must reject")
                };
                assert_eq!(
                    error.to_string(),
                    format!("Database error: {expected}: JavaScript error")
                );
                assert!(!format!("{error:?}").contains("private filename"));
            }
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
    fn filenames_preserve_digest_and_reject_non_event_entries() -> anyhow::Result<()> {
        let id = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        let filename = format!("{}.yaml", "A".repeat(43));
        assert_eq!(
            serde_json::to_value(LocalFolderEventName::from(&id).file)?,
            filename
        );
        assert!(
            matches!(EventFile::from(filename.as_str()), EventFile::Event(actual) if actual == id)
        );
        assert!(matches!(
            EventFile::from(".yaml"),
            EventFile::InvalidDigest(_)
        ));
        for name in ["event.json", "../event.yaml", "README"] {
            assert!(matches!(EventFile::from(name), EventFile::Other));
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
    async fn entries_and_values_filter_event_files_and_sort_records() -> anyhow::Result<()> {
        let first = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        let second = EventId::parse("sha256u:qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo")?;
        let first_name = format!("{}.yaml", "A".repeat(43));
        let second_name = "qqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqqo.yaml".to_owned();
        for method in ["entries", "values"] {
            let fixture = EventFixture::new(StreamOutcome::Success)?;
            let items = Array::new();
            for (name, kind) in [
                (second_name.clone(), "file"),
                ("notes.txt".to_owned(), "file"),
                ("notes.yaml".to_owned(), "file"),
                (first_name.clone(), "file"),
                (second_name.clone(), "directory"),
            ] {
                let file = Object::assign(&Object::new(), &fixture.file);
                for (key, value) in [("name", name.as_str()), ("kind", kind)] {
                    Reflect::set(&file, &JsString::from(key), &JsString::from(value)).map_err(
                        |error| {
                            FolderFailure::from(error.unchecked_ref::<Object>())
                                .into_error(FolderOperation::Fixture)
                        },
                    )?;
                }
                if method == "entries" {
                    items.push(&Array::of2(&JsString::from(name), &file));
                } else {
                    items.push(&file);
                }
            }
            let index = Cell::new(0);
            let next = Closure::<dyn FnMut() -> Promise>::new(move || {
                let value = Object::new();
                let done = index.get() >= items.length();
                if let Err(error) =
                    Reflect::set(&value, &JsString::from("done"), &Boolean::from(done))
                {
                    return Promise::reject(&error);
                }
                if !done {
                    if let Err(error) =
                        Reflect::set(&value, &JsString::from("value"), &items.get(index.get()))
                    {
                        return Promise::reject(&error);
                    }
                    index.set(index.get() + 1);
                }
                Promise::resolve(&value).unchecked_into::<Promise>()
            });
            let iterator = Object::new();
            Reflect::set(&iterator, &JsString::from("next"), next.as_ref()).map_err(|error| {
                FolderFailure::from(error.unchecked_ref::<Object>())
                    .into_error(FolderOperation::Fixture)
            })?;
            let enumerate = Closure::<dyn FnMut() -> Object>::new(move || iterator.clone());
            Reflect::set(
                &fixture.directory,
                &JsString::from(method),
                enumerate.as_ref(),
            )
            .map_err(|error| {
                FolderFailure::from(error.unchecked_ref::<Object>())
                    .into_error(FolderOperation::Fixture)
            })?;
            let records = OpenedLocalFolder::observe(fixture.directory.clone())
                .await?
                .read_events(&fixture_location()?)
                .await?;
            assert_eq!(records.len(), 2);
            assert_eq!(records[0].event_id, first.as_str());
            assert_eq!(records[1].event_id, second.as_str());
            assert!(records.iter().all(|record| record.content.is_empty()));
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
    async fn directory_names_list_only_named_subdirectories() -> anyhow::Result<()> {
        let items = Array::new();
        for (name, kind) in [
            ("store_b", "directory"),
            ("notes.txt", "file"),
            ("store_a", "directory"),
            ("", "directory"),
        ] {
            let handle = Object::new();
            Reflect::set(&handle, &JsString::from("kind"), &JsString::from(kind)).map_err(
                |error| {
                    FolderFailure::from(error.unchecked_ref::<Object>())
                        .into_error(FolderOperation::Fixture)
                },
            )?;
            items.push(&Array::of2(&JsString::from(name), &handle));
        }
        let index = Cell::new(0);
        let next = Closure::<dyn FnMut() -> Promise>::new(move || {
            let value = Object::new();
            let done = index.get() >= items.length();
            if let Err(error) = Reflect::set(&value, &JsString::from("done"), &Boolean::from(done))
            {
                return Promise::reject(&error);
            }
            if !done {
                if let Err(error) =
                    Reflect::set(&value, &JsString::from("value"), &items.get(index.get()))
                {
                    return Promise::reject(&error);
                }
                index.set(index.get() + 1);
            }
            Promise::resolve(&value).unchecked_into::<Promise>()
        });
        let iterator = Object::new();
        Reflect::set(&iterator, &JsString::from("next"), next.as_ref()).map_err(|error| {
            FolderFailure::from(error.unchecked_ref::<Object>())
                .into_error(FolderOperation::Fixture)
        })?;
        let enumerate = Closure::<dyn FnMut() -> Object>::new(move || iterator.clone());
        let directory = Object::new();
        Reflect::set(&directory, &JsString::from("entries"), enumerate.as_ref()).map_err(
            |error| {
                FolderFailure::from(error.unchecked_ref::<Object>())
                    .into_error(FolderOperation::Fixture)
            },
        )?;
        assert_eq!(
            FolderObject::from(&directory).directory_names().await?,
            ["store_b", "store_a"]
        );
        Ok(())
    }
}
