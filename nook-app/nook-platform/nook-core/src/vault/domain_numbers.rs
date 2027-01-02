//! Numeric domains owned by vault storage, policy, paging, and synchronization.

use crate::vault::vault_format::StoredVaultYaml;
use nook_app_common::{ObjectVersion, Versioned};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::fmt;
use tsify::Tsify;

/// Number of unresolved vault-storage security conflicts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VaultSecurityConflictCount(usize);

impl VaultSecurityConflictCount {
    pub(crate) const fn is_nonzero(self) -> bool {
        self.0 > 0
    }
}

impl From<usize> for VaultSecurityConflictCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<VaultSecurityConflictCount> for usize {
    fn from(value: VaultSecurityConflictCount) -> Self {
        value.0
    }
}

/// Number of configured vault synchronization providers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VaultSyncProviderCount(usize);

impl VaultSyncProviderCount {
    pub(crate) const fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub(crate) const fn is_nonzero(self) -> bool {
        self.0 > 0
    }
}

impl From<usize> for VaultSyncProviderCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<VaultSyncProviderCount> for usize {
    fn from(value: VaultSyncProviderCount) -> Self {
        value.0
    }
}

/// Number of local vaults available for selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LocalVaultCount(usize);

impl LocalVaultCount {
    pub(crate) const fn is_multiple(self) -> bool {
        self.0 > 1
    }
}

impl From<usize> for LocalVaultCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<LocalVaultCount> for usize {
    fn from(value: LocalVaultCount) -> Self {
        value.0
    }
}

/// Number of devices enrolled for vault recovery.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnrolledDeviceCount(usize);

impl EnrolledDeviceCount {
    pub(crate) const fn is_at_most_one(self) -> bool {
        self.0 <= 1
    }
}

impl From<usize> for EnrolledDeviceCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<EnrolledDeviceCount> for usize {
    fn from(value: EnrolledDeviceCount) -> Self {
        value.0
    }
}

/// Number of secret records matching a page query.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SecretRecordCount(usize);

impl SecretRecordCount {
    pub(crate) const fn is_zero(self) -> bool {
        self.0 == 0
    }

    pub(crate) const fn is_at_least(self, threshold: usize) -> bool {
        self.0 >= threshold
    }
}

impl From<usize> for SecretRecordCount {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<SecretRecordCount> for usize {
    fn from(value: SecretRecordCount) -> Self {
        value.0
    }
}

/// Zero-based offset into a secret-query result set.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct SecretPageOffset(usize);

impl SecretPageOffset {
    pub(crate) const fn normalized_for(
        self,
        total: SecretRecordCount,
        page_size: SecretPageLimit,
    ) -> Self {
        if total.0 == 0 || page_size.0 == 0 || self.0 < total.0 {
            return self;
        }
        Self(((total.0 - 1) / page_size.0) * page_size.0)
    }
}

impl From<usize> for SecretPageOffset {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<SecretPageOffset> for usize {
    fn from(value: SecretPageOffset) -> Self {
        value.0
    }
}

/// Maximum number of secret records requested in one page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SecretPageLimit(usize);

impl From<usize> for SecretPageLimit {
    fn from(value: usize) -> Self {
        Self(value)
    }
}

impl From<SecretPageLimit> for usize {
    fn from(value: SecretPageLimit) -> Self {
        value.0
    }
}

/// Stable encrypted search-catalog bucket identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretSearchCatalogBucket(u8);

impl SecretSearchCatalogBucket {
    fn fmt_out_of_range(self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "bucket {} is out of range", self.0)
    }
}

#[derive(derive_more::From)]
pub(crate) struct OutOfRangeBucket<'a>(&'a SecretSearchCatalogBucket);

impl fmt::Display for OutOfRangeBucket<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt_out_of_range(formatter)
    }
}

impl From<u8> for SecretSearchCatalogBucket {
    fn from(value: u8) -> Self {
        Self(value)
    }
}

impl From<SecretSearchCatalogBucket> for u8 {
    fn from(value: SecretSearchCatalogBucket) -> Self {
        value.0
    }
}

/// Configured vault idle timeout in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultIdleTimeoutMilliseconds(u32);

impl From<u32> for VaultIdleTimeoutMilliseconds {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<VaultIdleTimeoutMilliseconds> for u32 {
    fn from(value: VaultIdleTimeoutMilliseconds) -> Self {
        value.0
    }
}

/// Configured warning interval before vault idle locking, in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultIdleWarningMilliseconds(u32);

impl From<u32> for VaultIdleWarningMilliseconds {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<VaultIdleWarningMilliseconds> for u32 {
    fn from(value: VaultIdleWarningMilliseconds) -> Self {
        value.0
    }
}

/// Configured vault synchronization interval in milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultSyncIntervalMilliseconds(u32);

impl From<u32> for VaultSyncIntervalMilliseconds {
    fn from(value: u32) -> Self {
        Self(value)
    }
}

impl From<VaultSyncIntervalMilliseconds> for u32 {
    fn from(value: VaultSyncIntervalMilliseconds) -> Self {
        value.0
    }
}

/// Projection-cache schema version observed at the YAML boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct VaultSchemaVersion(ObjectVersion);

impl VaultSchemaVersion {
    pub const CHANGE_HISTORY: &'static str =
        include_str!("../../format-history/vault-projection.json");

    /// Independently declared semantic version of the current writer contract.
    pub const SCHEMA_SEMVER: Version = Version::new(2, 0, 0);

    pub const CURRENT: Self = Self(StoredVaultYaml::VERSION);
}

impl From<ObjectVersion> for VaultSchemaVersion {
    fn from(value: ObjectVersion) -> Self {
        Self(value)
    }
}

impl From<VaultSchemaVersion> for ObjectVersion {
    fn from(VaultSchemaVersion(version): VaultSchemaVersion) -> Self {
        version
    }
}

impl fmt::Display for VaultSchemaVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Monotonic revision of a persisted vault projection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct VaultVersion(u64);

impl From<u64> for VaultVersion {
    fn from(value: u64) -> Self {
        Self(value)
    }
}

impl From<VaultVersion> for u64 {
    fn from(value: VaultVersion) -> Self {
        value.0
    }
}

impl From<VaultVersion> for crate::ProviderSyncedVaultVersion {
    fn from(VaultVersion(counter): VaultVersion) -> Self {
        match i64::try_from(counter) {
            Ok(version) if version > 0 => Self::Version(version.into()),
            Ok(_) | Err(_) => Self::Unknown,
        }
    }
}

impl fmt::Display for VaultVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Signed database representation of a provider's last synchronized vault version.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Tsify)]
#[serde(transparent)]
#[tsify(type = "number")]
pub struct ProviderSyncedVaultVersionValue(i64);

impl From<i64> for ProviderSyncedVaultVersionValue {
    fn from(value: i64) -> Self {
        Self(value)
    }
}

impl From<ProviderSyncedVaultVersionValue> for i64 {
    fn from(value: ProviderSyncedVaultVersionValue) -> Self {
        value.0
    }
}
