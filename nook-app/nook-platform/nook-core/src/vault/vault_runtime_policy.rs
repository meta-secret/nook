//! Portable vault lifecycle policy shared by web and future native hosts.
//!
//! Host adapters supply raw configuration values. Core decides which values
//! are safe to honor and provides production-safe defaults.

#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]

use std::num::ParseIntError;

pub const DEFAULT_VAULT_IDLE_TIMEOUT_MS: u32 = 5 * 60_000;
pub const DEFAULT_VAULT_IDLE_WARNING_MS: u32 = 30_000;
pub const MIN_VAULT_IDLE_TIMEOUT_MS: u32 = 1_000;
pub const DEFAULT_VAULT_SYNC_INTERVAL_MS: u32 = 60_000;
pub const MIN_VAULT_SYNC_INTERVAL_MS: u32 = 250;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ClientRunMode {
    #[serde(alias = "development", alias = "test")]
    Local,
    Dev,
    #[serde(alias = "production")]
    Prod,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("unknown client run mode")]
pub struct UnknownClientRunMode;

impl TryFrom<&str> for ClientRunMode {
    type Error = UnknownClientRunMode;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        use serde::Deserialize;
        use serde::de::value::{Error, StrDeserializer};

        Self::deserialize(StrDeserializer::<Error>::new(value)).map_err(|_| UnknownClientRunMode)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeConfigValue<'a> {
    Unset,
    Set(&'a str),
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
enum RuntimeMillisError {
    #[error("timer setting is unset")]
    Unset,
    #[error("timer setting is empty")]
    Empty,
    #[error("invalid millisecond value")]
    Invalid(#[from] ParseIntError),
    #[error("timer setting is below the permitted minimum")]
    BelowMinimum,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RuntimeMillisRequest<'a> {
    raw: RuntimeConfigValue<'a>,
    minimum: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VaultRuntimePolicy {
    run_mode: ClientRunMode,
    expose_test_capabilities: RuntimeTestCapabilityExposure,
}

impl VaultRuntimePolicy {
    #[must_use]
    pub const fn new(
        run_mode: ClientRunMode,
        expose_test_capabilities: RuntimeTestCapabilityExposure,
    ) -> Self {
        Self {
            run_mode,
            expose_test_capabilities,
        }
    }

    #[must_use]
    pub const fn run_mode(self) -> ClientRunMode {
        self.run_mode
    }

    #[must_use]
    pub const fn expose_test_capabilities(self) -> bool {
        matches!(
            self.expose_test_capabilities,
            RuntimeTestCapabilityExposure::Exposed
        )
    }

    #[must_use]
    pub const fn allow_fast_idle(self) -> bool {
        !matches!(self.run_mode, ClientRunMode::Prod)
            || matches!(
                self.expose_test_capabilities,
                RuntimeTestCapabilityExposure::Exposed
            )
    }

    #[must_use]
    pub const fn allow_fast_sync(self) -> bool {
        !matches!(self.run_mode, ClientRunMode::Prod)
            || matches!(
                self.expose_test_capabilities,
                RuntimeTestCapabilityExposure::Exposed
            )
    }

    #[must_use]
    pub const fn expose_debug_hooks(self) -> bool {
        !matches!(self.run_mode, ClientRunMode::Prod)
            || matches!(
                self.expose_test_capabilities,
                RuntimeTestCapabilityExposure::Exposed
            )
    }

    #[must_use]
    pub fn resolve_vault_idle_timeout_ms(
        self,
        raw: RuntimeConfigValue<'_>,
    ) -> crate::VaultIdleTimeoutMilliseconds {
        if !self.allow_fast_idle() {
            return DEFAULT_VAULT_IDLE_TIMEOUT_MS.into();
        }
        Self::parse_config_millis(RuntimeMillisRequest {
            raw,
            minimum: MIN_VAULT_IDLE_TIMEOUT_MS,
        })
        .unwrap_or(DEFAULT_VAULT_IDLE_TIMEOUT_MS)
        .into()
    }

    #[must_use]
    pub fn resolve_vault_idle_warning_ms(
        self,
        raw: RuntimeConfigValue<'_>,
    ) -> crate::VaultIdleWarningMilliseconds {
        if !self.allow_fast_idle() {
            return DEFAULT_VAULT_IDLE_WARNING_MS.into();
        }
        Self::parse_config_millis(RuntimeMillisRequest { raw, minimum: 0 })
            .unwrap_or(DEFAULT_VAULT_IDLE_WARNING_MS)
            .into()
    }

    #[must_use]
    pub fn resolve_vault_sync_interval_ms(
        self,
        raw: RuntimeConfigValue<'_>,
    ) -> crate::VaultSyncIntervalMilliseconds {
        if !self.allow_fast_sync() {
            return DEFAULT_VAULT_SYNC_INTERVAL_MS.into();
        }
        Self::parse_config_millis(RuntimeMillisRequest {
            raw,
            minimum: MIN_VAULT_SYNC_INTERVAL_MS,
        })
        .unwrap_or(DEFAULT_VAULT_SYNC_INTERVAL_MS)
        .into()
    }
    /// Advance only after a successful authenticated, unchanged cloud pull.
    /// Browser timers accept a signed 32-bit delay. Saturate before converting.
    #[must_use]
    pub fn next_vault_sync_interval_ms(
        self,
        base: crate::VaultSyncIntervalMilliseconds,
        current: crate::VaultSyncIntervalMilliseconds,
    ) -> crate::VaultSyncIntervalMilliseconds {
        let minimum = if self.allow_fast_sync() {
            MIN_VAULT_SYNC_INTERVAL_MS
        } else {
            DEFAULT_VAULT_SYNC_INTERVAL_MS
        };
        let base = u32::from(base).max(minimum);
        u32::from(current)
            .max(base)
            .saturating_mul(2)
            .min(base.saturating_mul(4))
            .min(i32::MAX.unsigned_abs())
            .into()
    }

    fn parse_config_millis(request: RuntimeMillisRequest<'_>) -> Result<u32, RuntimeMillisError> {
        let RuntimeMillisRequest { raw, minimum } = request;
        let RuntimeConfigValue::Set(raw) = raw else {
            return Err(RuntimeMillisError::Unset);
        };
        let raw = raw.trim();
        if raw.is_empty() {
            return Err(RuntimeMillisError::Empty);
        }
        let value = raw.parse::<u32>()?;
        if value >= minimum {
            Ok(value)
        } else {
            Err(RuntimeMillisError::BelowMinimum)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_mode_aliases_are_classified_in_core() {
        assert!(ClientRunMode::try_from("localDev").is_err());
        for alias in ["local", "development", "test"] {
            assert_eq!(ClientRunMode::try_from(alias), Ok(ClientRunMode::Local));
        }
        assert_eq!(ClientRunMode::try_from("dev"), Ok(ClientRunMode::Dev));
        assert_eq!(ClientRunMode::try_from("prod"), Ok(ClientRunMode::Prod));
        assert_eq!(
            ClientRunMode::try_from("production"),
            Ok(ClientRunMode::Prod)
        );
        assert_eq!(
            ClientRunMode::try_from("preview"),
            Err(UnknownClientRunMode)
        );
    }

    #[test]
    fn timer_admission_distinguishes_missing_invalid_and_short_intervals() {
        let parse = |raw| {
            VaultRuntimePolicy::parse_config_millis(RuntimeMillisRequest {
                raw,
                minimum: MIN_VAULT_SYNC_INTERVAL_MS,
            })
        };
        assert_eq!(
            parse(RuntimeConfigValue::Unset),
            Err(RuntimeMillisError::Unset)
        );
        assert_eq!(
            parse(RuntimeConfigValue::Set("  ")),
            Err(RuntimeMillisError::Empty)
        );
        assert_eq!(
            parse(RuntimeConfigValue::Set("1")),
            Err(RuntimeMillisError::BelowMinimum)
        );
        assert!(matches!(
            parse(RuntimeConfigValue::Set("bad")),
            Err(RuntimeMillisError::Invalid(_))
        ));
        assert_eq!(parse(RuntimeConfigValue::Set(" 250 ")), Ok(250));
    }

    #[test]
    fn unchanged_cloud_pulls_double_the_cadence_within_timer_limits() {
        let policy = VaultRuntimePolicy::new(ClientRunMode::Local, false.into());
        let next = |base: u32, current: u32| {
            u32::from(policy.next_vault_sync_interval_ms(base.into(), current.into()))
        };
        assert_eq!(next(300, 300), 600);
        assert_eq!(next(300, 600), 1200);
        assert_eq!(next(300, 1200), 1200);
        assert_eq!(next(300, u32::MAX), 1200);
        assert_eq!(next(u32::MAX, u32::MAX), i32::MAX.unsigned_abs());
        let prod = VaultRuntimePolicy::new(ClientRunMode::Prod, false.into());
        assert_eq!(
            u32::from(prod.next_vault_sync_interval_ms(1.into(), 1.into())),
            120_000
        );
    }

    #[test]
    fn production_ignores_unsafe_fast_overrides() {
        let policy = VaultRuntimePolicy::new(ClientRunMode::Prod, (false).into());
        assert_eq!(
            u32::from(policy.resolve_vault_idle_timeout_ms(RuntimeConfigValue::Set("1000"))),
            DEFAULT_VAULT_IDLE_TIMEOUT_MS
        );
        assert_eq!(
            u32::from(policy.resolve_vault_idle_warning_ms(RuntimeConfigValue::Set("0"))),
            DEFAULT_VAULT_IDLE_WARNING_MS
        );
        assert_eq!(
            u32::from(policy.resolve_vault_sync_interval_ms(RuntimeConfigValue::Set("250"))),
            DEFAULT_VAULT_SYNC_INTERVAL_MS
        );
        assert!(!policy.expose_debug_hooks());
    }

    #[test]
    fn local_and_explicit_test_modes_honor_valid_overrides() {
        let local = VaultRuntimePolicy::new(ClientRunMode::Local, (false).into());
        assert_eq!(
            u32::from(local.resolve_vault_idle_timeout_ms(RuntimeConfigValue::Set("1200"))),
            1200
        );
        assert_eq!(
            u32::from(local.resolve_vault_idle_warning_ms(RuntimeConfigValue::Set("0"))),
            0
        );
        assert_eq!(
            u32::from(local.resolve_vault_sync_interval_ms(RuntimeConfigValue::Set("300"))),
            300
        );
        assert_eq!(
            u32::from(local.resolve_vault_idle_timeout_ms(RuntimeConfigValue::Set("999"))),
            DEFAULT_VAULT_IDLE_TIMEOUT_MS
        );
        assert_eq!(
            u32::from(local.resolve_vault_sync_interval_ms(RuntimeConfigValue::Set("249"))),
            DEFAULT_VAULT_SYNC_INTERVAL_MS
        );

        let production_test = VaultRuntimePolicy::new(ClientRunMode::Prod, (true).into());
        assert_eq!(
            u32::from(
                production_test.resolve_vault_idle_timeout_ms(RuntimeConfigValue::Set("1000"))
            ),
            1000
        );
        assert!(production_test.expose_debug_hooks());
    }
}

/// Explicit host configuration, distinct from production run mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeTestCapabilityExposure {
    Hidden,
    Exposed,
}
impl From<bool> for RuntimeTestCapabilityExposure {
    fn from(exposed: bool) -> Self {
        if exposed { Self::Exposed } else { Self::Hidden }
    }
}
