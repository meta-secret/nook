//! Permission observation for the File System Access API.
//! Acquiring a handle does not prevent a later browser operation from refusing it.
use super::{FolderCallArgument, FolderInvocation, FolderMethod, FolderObject};
use crate::NookError;
use crate::storage::provider_request::{ProviderOperationError, folder::FolderMember};
use js_sys::Object;

#[derive(strum::EnumString)]
#[strum(serialize_all = "lowercase")]
enum FolderPermission {
    Granted,
    Prompt,
    Denied,
}

/// A request is possible only after a query returned a non-grant string.
struct PendingPermission {
    handle: Object,
    descriptor: Object,
}

enum WritePermission {
    Ready(OpenedLocalFolder),
    NeedsRequest(PendingPermission),
}

/// Browsers without a usable query result enforce access on the operation itself.
/// Keep this distinct from an affirmative grant.
enum FolderAccess {
    BrowserEnforced(Object),
    Granted(Object),
}

pub(crate) struct OpenedLocalFolder {
    access: FolderAccess,
}

impl<'a> From<&'a OpenedLocalFolder> for FolderObject<'a> {
    fn from(folder: &'a OpenedLocalFolder) -> Self {
        let object = match &folder.access {
            FolderAccess::BrowserEnforced(handle) | FolderAccess::Granted(handle) => handle,
        };
        Self { object }
    }
}

impl OpenedLocalFolder {
    pub(in super::super) async fn observe(handle: Object) -> Result<Self, NookError> {
        match WritePermission::query(handle).await? {
            WritePermission::Ready(folder) => Ok(folder),
            WritePermission::NeedsRequest(pending) => pending.request().await,
        }
    }
}

impl WritePermission {
    async fn query(handle: Object) -> Result<Self, NookError> {
        let descriptor = FolderObject::permission_descriptor()?;
        let folder = FolderObject::from(&handle);
        let FolderMethod::Callable(query) = folder.method(FolderMember::QueryPermission)? else {
            return Ok(Self::Ready(OpenedLocalFolder {
                access: FolderAccess::BrowserEnforced(handle),
            }));
        };
        let observation = folder
            .invoke(FolderInvocation {
                function: query,
                call: FolderCallArgument {
                    name: FolderMember::QueryPermission,
                    argument: &descriptor,
                },
            })
            .await?;
        match observation.as_string().map(|value| value.parse()) {
            None => Ok(Self::Ready(OpenedLocalFolder {
                access: FolderAccess::BrowserEnforced(handle),
            })),
            Some(Ok(FolderPermission::Granted)) => Ok(Self::Ready(OpenedLocalFolder {
                access: FolderAccess::Granted(handle),
            })),
            Some(Ok(FolderPermission::Prompt | FolderPermission::Denied) | Err(_)) => {
                Ok(Self::NeedsRequest(PendingPermission { handle, descriptor }))
            }
        }
    }
}

impl PendingPermission {
    async fn request(self) -> Result<OpenedLocalFolder, NookError> {
        let folder = FolderObject::from(&self.handle);
        let FolderMethod::Callable(request) = folder.method(FolderMember::RequestPermission)?
        else {
            return Err(NookError::Database(
                "Folder permission was not granted.".to_owned(),
            ));
        };
        let observation = folder
            .invoke(FolderInvocation {
                function: request,
                call: FolderCallArgument {
                    name: FolderMember::RequestPermission,
                    argument: &self.descriptor,
                },
            })
            .await?;
        match observation.as_string().map(|value| value.parse()) {
            Some(Ok(FolderPermission::Granted)) => Ok(OpenedLocalFolder {
                access: FolderAccess::Granted(self.handle),
            }),
            Some(Err(source)) => Err(ProviderOperationError::Permission(source).into()),
            None | Some(Ok(FolderPermission::Prompt | FolderPermission::Denied)) => Err(
                NookError::Database("Folder permission was not granted.".to_owned()),
            ),
        }
    }
}
