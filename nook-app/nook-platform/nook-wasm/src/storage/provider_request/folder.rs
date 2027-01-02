//! File System Access exceptions can contain folder names, arbitrary callback
//! data or getters that throw again. Only observe their class and call site.
use super::ProviderOperationError;
use crate::NookError;
use crate::failure_projection::ThrownValue;
use js_sys::Object;
use nook_core::ForeignErrorClass;
use wasm_bindgen::JsCast;

#[derive(Debug, thiserror::Error)]
#[error("JavaScript error ({class:?})")]
pub struct FolderFailure {
    class: ForeignErrorClass,
}

impl From<&Object> for FolderFailure {
    fn from(value: &Object) -> Self {
        let class = value
            .dyn_ref::<js_sys::Error>()
            .map_or(ForeignErrorClass::NonError, ThrownValue::class);
        Self { class }
    }
}

impl FolderFailure {
    pub(in crate::storage) fn into_error(self, operation: FolderOperation) -> NookError {
        ProviderOperationError::Folder {
            operation,
            source: self,
        }
        .into()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PickerFailure {
    #[error("Directory picker call failed")]
    Call(#[source] FolderFailure),
    #[error("Directory picker request rejected")]
    Rejected(#[source] FolderFailure),
}

#[derive(Clone, Copy, Debug, strum::Display)]
#[strum(serialize_all = "camelCase")]
pub enum FolderMember {
    Close,
    CreateWritable,
    Done,
    Entries,
    GetDirectoryHandle,
    GetFile,
    GetFileHandle,
    Handle,
    Kind,
    Name,
    QueryPermission,
    RemoveEntry,
    RequestPermission,
    ShowDirectoryPicker,
    Value,
    Values,
    Write,
}

#[derive(Debug, strum::Display)]
pub enum FolderOperation {
    #[strum(serialize = "Could not read {0}")]
    Read(FolderMember),
    #[strum(serialize = "{0} call failed")]
    Call(FolderMember),
    #[strum(serialize = "{0} failed")]
    Rejected(FolderMember),
    #[strum(serialize = "Could not build options object")]
    LookupOptions,
    #[strum(serialize = "Could not build permission descriptor")]
    PermissionDescriptor,
    #[strum(serialize = "Could not store local folder id")]
    StoreId,
    #[strum(serialize = "Could not store local folder handle")]
    StoreHandle,
    #[strum(serialize = "Could not build directory picker options")]
    PickerOptions,
    #[strum(serialize = "Directory iterator next failed")]
    IteratorNext,
    #[strum(serialize = "Directory iterator next rejected")]
    IteratorRejected,
    #[strum(serialize = "removeEntry options failed")]
    RemovalOptions,
    #[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
    #[strum(serialize = "Local folder fixture failed")]
    Fixture,
}
