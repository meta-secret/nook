//! Export the wire discriminator and declared semantic version for each current writer.
//! Browser storage format metadata is reported by the compiled Simple WASM artifact.

use nook_app_common::ObjectVersion;
use nook_core::format_history::{FormatChange, FormatHistory, FormatHistoryError};
use nook_core::{
    IdentityEventSchemaVersion, LOCAL_IDENTITY_KEYRING_VERSION, LocalIdentityKeyring,
    VaultEventSchemaVersion, VaultFormatDocument, VaultSchemaVersion,
};
use semver::Version;
use serde::Serialize;
use std::io;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WriterSchema<T> {
    wire_version: T,
    version: Version,
    changes: Vec<FormatChange>,
}

impl<T> WriterSchema<T> {
    fn read(wire_version: T, version: Version, source: &str) -> Result<Self, FormatHistoryError> {
        let changes = FormatHistory::read(source)?.for_current(&version)?;
        Ok(Self {
            wire_version,
            version,
            changes,
        })
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WriterSchemas {
    vault_projection: WriterSchema<VaultSchemaVersion>,
    vault_event: WriterSchema<VaultEventSchemaVersion>,
    identity_event: WriterSchema<IdentityEventSchemaVersion>,
    local_identity_keyring: WriterSchema<ObjectVersion>,
}

#[derive(Debug, thiserror::Error)]
enum ReportError {
    #[error(transparent)]
    History(#[from] FormatHistoryError),
    #[error("Cannot write schema inventory: {0}")]
    Output(#[from] serde_json::Error),
}

fn main() -> Result<(), ReportError> {
    let schemas = WriterSchemas {
        vault_projection: WriterSchema::read(
            VaultFormatDocument::current_schema_version(),
            VaultSchemaVersion::SCHEMA_SEMVER,
            VaultSchemaVersion::CHANGE_HISTORY,
        )?,
        vault_event: WriterSchema::read(
            VaultEventSchemaVersion::CURRENT,
            VaultEventSchemaVersion::SCHEMA_SEMVER,
            VaultEventSchemaVersion::CHANGE_HISTORY,
        )?,
        identity_event: WriterSchema::read(
            IdentityEventSchemaVersion::CURRENT,
            IdentityEventSchemaVersion::SCHEMA_SEMVER,
            IdentityEventSchemaVersion::CHANGE_HISTORY,
        )?,
        local_identity_keyring: WriterSchema::read(
            LOCAL_IDENTITY_KEYRING_VERSION,
            LocalIdentityKeyring::SCHEMA_SEMVER,
            LocalIdentityKeyring::CHANGE_HISTORY,
        )?,
    };
    Ok(serde_json::to_writer(io::stdout().lock(), &schemas)?)
}
