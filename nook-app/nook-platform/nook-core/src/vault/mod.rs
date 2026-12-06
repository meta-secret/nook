//! Vault storage formats, event log, projection, ids, and session persistence.

pub(crate) mod database;
pub(crate) mod device_access;
pub(crate) mod domain_numbers;
pub(crate) mod identity_health;
pub(crate) mod passkey_detail_read;
pub(crate) mod passkey_device_hint;
pub(crate) mod secret_history;
pub(crate) mod vault_access_diagnostics;
pub(crate) mod vault_architecture;
pub(crate) mod vault_client_policy;
pub(crate) mod vault_connect;
pub(crate) mod vault_event_session;
pub(crate) mod vault_format;
pub(crate) mod vault_generation;
pub(crate) mod vault_ids;
pub(crate) mod vault_runtime_policy;
pub(crate) mod vault_search_catalog;
pub(crate) mod vault_sentinel_genesis;
pub(crate) mod vault_sentinel_onboarding;
pub(crate) mod vault_sentinel_unlock;
pub(crate) mod vault_session;
pub(crate) mod vault_session_cache;
pub(crate) mod vault_wire;
