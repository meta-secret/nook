//! Selection and current-installation evidence used while projecting a directory.
use nook_core::{AppId, StoreId};

#[derive(Clone, Copy)]
pub(crate) enum VaultSnapshotScope<'a> {
    Directory,
    Selected(&'a StoreId),
}
pub(super) enum SnapshotVaultSelection {
    Directory,
    Selected(StoreId),
}
impl<'a> From<&'a SnapshotVaultSelection> for VaultSnapshotScope<'a> {
    fn from(selection: &'a SnapshotVaultSelection) -> Self {
        match selection {
            SnapshotVaultSelection::Directory => Self::Directory,
            SnapshotVaultSelection::Selected(store_id) => Self::Selected(store_id),
        }
    }
}
pub(crate) enum CurrentAppId {
    Unidentified,
    Identified(AppId),
}
impl From<&str> for CurrentAppId {
    fn from(value: &str) -> Self {
        match AppId::parse(value) {
            Ok(app_id) => Self::Identified(app_id),
            Err(_) => Self::Unidentified,
        }
    }
}
