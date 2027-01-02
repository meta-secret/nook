//! Leveled application logger owned by WASM and persisted in `IndexedDB` (rexie).
//!
//! This is the single source of truth for Nook's application logging. It is
//! built on the [`tracing`] ecosystem so that domain logic in `nook-core` can
//! emit structured events (`tracing::debug!/warn!/error!`) that land in the
//! same store as web-layer logs.
//!
//! Two producers feed one persistence queue:
//! - **Rust `tracing` events** flow through a reloadable global level filter
//!   into [`IndexedDbLayer`], which appends a [`LogEntry`] and echoes to the
//!   console via the JS `window.__nookConsole` bridge.
//! - **The web layer** (`$lib/runtime/log`) forwards `createLogger(scope).info(…)`
//!   calls to [`log_record`] (persist-only; the web layer owns console echo).
//!
//! Persistence is **level-gated**: only entries at or above the active level
//! (set via [`log_set_level`]) are echoed and appended to the `nook_logs`
//! `IndexedDB` database (ring buffer, newest ~[`LOG_MAX_ENTRIES`] kept). To
//! capture more detail for a post-mortem, lower the level (e.g. `debug`/`trace`)
//! and reproduce — nothing below the threshold is stored.
//!
//! Appends are buffered in memory and written behind a JS-driven flush so
//! logging never blocks callers. Levels are `tracing`'s own [`Level`]; a level
//! string that names none of the five is refused, never read as another.

use crate::NookDatabase;
use crate::NookError;
use crate::TypedOutput;
use crate::storage::BrowserStoreFailure;
use js_sys::Date;
use nook_core::IsoTimestamp;
use rexie::{ObjectStore, Rexie, TransactionMode, TransactionResult};
use serde_json::{Map, Value};
use serde_wasm_bindgen::from_value;
use std::cell::{Cell, RefCell};
use std::cmp::Ordering;
use std::{fmt, mem};
use tracing::field::{Field, Visit};
use tracing::{Level, subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::fmt::format::DefaultFields;
use tracing_subscriber::layer::{Context, SubscriberExt};
use tracing_subscriber::registry::Registry;
use tracing_subscriber::reload::{self, Layer as ReloadLayer};
use wasm_bindgen::prelude::wasm_bindgen;

const LOG_DB_NAME: &str = "nook_logs";
const LOG_STORE: &str = "logs";
/// Keep at most this many entries persisted (oldest trimmed first).
const LOG_MAX_ENTRIES: u32 = 5000;
/// Extra slack so trimming runs in batches, not on every append.
const LOG_TRIM_SLACK: u32 = 500;

#[wasm_bindgen]
extern "C" {
    /// Echo a line to the browser console using the ORIGINAL (unpatched)
    /// `console.*` methods captured by the web layer. Guarded with `catch` so
    /// calls before the bridge is installed are silently ignored.
    #[wasm_bindgen(catch, js_namespace = ["window", "__nookConsole"], js_name = echo)]
    fn console_echo_js(level: &str, text: &str) -> Result<(), js_sys::Error>;
}

/// Metadata retains the existing omitted-property/string wire representation.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub(crate) enum LogMetadata {
    Json(String),
    #[default]
    NoFields,
}
impl LogMetadata {
    fn omitted(&self) -> bool {
        matches!(self, Self::NoFields)
    }
}
enum LogFilterInstallation {
    NotInstalled,
    Installed(Box<dyn Fn(LevelFilter) -> Result<(), reload::Error>>),
}
#[derive(Default)]
enum LogScope {
    #[default]
    EventTarget,
    Explicit(String),
}
pub(crate) enum LogThreshold {
    AllLevels,
    Minimum(Level),
}
impl LogThreshold {
    /// The entries this threshold keeps: every one, or those at or above the
    /// minimum. An entry whose stored level names none of the five fails the
    /// read instead of being kept.
    fn admitted(&self, entries: Vec<LogEntry>) -> Result<Vec<LogEntry>, NookError> {
        entries.into_iter().try_fold(Vec::new(), |mut kept, entry| {
            let level = LogEntry::parse_level(&entry.level)?;
            match self {
                Self::AllLevels => kept.push(entry),
                // `tracing` orders more verbose levels as greater.
                Self::Minimum(minimum) => match level.cmp(minimum) {
                    Ordering::Greater => {}
                    Ordering::Less | Ordering::Equal => kept.push(entry),
                },
            }
            Ok(kept)
        })
    }
}
pub(crate) enum LogPageLimit {
    AllEntries,
    Limited(u32),
}

#[derive(Clone, serde::Serialize, serde::Deserialize, tsify::Tsify)]
pub struct LogEntry {
    ts: nook_core::IsoTimestamp,
    level: String,
    scope: String,
    message: String,
    #[serde(skip_serializing_if = "LogMetadata::omitted", default)]
    #[tsify(optional, type = "string")]
    data: LogMetadata,
}

#[wasm_bindgen]
pub struct NookLogEntries(Vec<LogEntry>);

#[wasm_bindgen]
impl NookLogEntries {
    #[wasm_bindgen]
    pub fn to_array(&self) -> Result<Vec<tsify::Ts<LogEntry>>, crate::NookRejection> {
        let result = { self.0.clone() };
        Ok(result
            .iter()
            .map(TypedOutput::encode)
            .collect::<Result<Vec<_>, _>>()?)
    }
}

/// Only the operation and safe store classification survive an `IndexedDB`
/// failure. Neither the JS exception nor a serialized log row is retained.
#[derive(Debug, thiserror::Error)]
pub enum LogStoreError {
    #[error("logs db build error: {0}")]
    Open(#[source] BrowserStoreFailure),
    #[error("logs transaction error: {0}")]
    Transaction(#[source] BrowserStoreFailure),
    #[error("logs store error: {0}")]
    Store(#[source] BrowserStoreFailure),
    #[error("logs serialize error: {0}")]
    Encode(#[source] BrowserStoreFailure),
    #[error("logs add error: {0}")]
    Append(#[source] BrowserStoreFailure),
    #[error("logs count error: {0}")]
    Count(#[source] BrowserStoreFailure),
    #[error("logs keys error: {0}")]
    Keys(#[source] BrowserStoreFailure),
    #[error("logs delete error: {0}")]
    Trim(#[source] BrowserStoreFailure),
    #[error("logs transaction done error: {0}")]
    Complete(#[source] BrowserStoreFailure),
    #[error("logs get_all error: {0}")]
    Read(#[source] BrowserStoreFailure),
    #[error("logs clear error: {0}")]
    Clear(#[source] BrowserStoreFailure),
    #[error("logs clear transaction error: {0}")]
    ClearTransaction(#[source] BrowserStoreFailure),
    #[error("logs clear store error: {0}")]
    ClearStore(#[source] BrowserStoreFailure),
    #[error("logs clear completion error: {0}")]
    ClearCompletion(#[source] BrowserStoreFailure),
}

impl LogStoreError {
    fn require_commit(result: rexie::Result<TransactionResult>) -> Result<(), Self> {
        result
            .and_then(NookDatabase::require_commit)
            .map_err(|error| Self::Complete(error.into()))
    }
}

/// The log is diagnostic history. A damaged individual row must not prevent
/// retrieval of unrelated entries. The decoder may hold arbitrary JS values.
enum StoredLogRow {
    Readable(LogEntry),
    Malformed,
}

impl From<Result<LogEntry, serde_wasm_bindgen::Error>> for StoredLogRow {
    fn from(result: Result<LogEntry, serde_wasm_bindgen::Error>) -> Self {
        match result {
            Ok(entry) => Self::Readable(entry),
            Err(_) => Self::Malformed,
        }
    }
}

pub(crate) struct LoggerState {
    level: Level,
    /// Write-behind queue drained by [`log_flush`].
    pending: Vec<LogEntry>,
    /// Setter that moves the reloadable global `tracing` level filter. Boxed to
    /// avoid naming the reload handle's generic type.
    set_filter: LogFilterInstallation,
}

thread_local! {
    static LOGGER: RefCell<LoggerState> = const { RefCell::new(LoggerState {
        level: Level::INFO,
        pending: Vec::new(),
        set_filter: LogFilterInstallation::NotInstalled,
    }) };

    /// Guards one-time subscriber installation across HMR / repeated init.
    static INIT_DONE: Cell<bool> = const { Cell::new(false) };
}

impl LogEntry {
    fn now_iso() -> nook_core::IsoTimestamp {
        IsoTimestamp::from_trusted(Date::new_0().to_iso_string().into())
    }

    /// The level a page or a stored entry names: one of the five by name in
    /// any case, or "1" (error) to "5" (trace), as `tracing` reads them.
    fn parse_level(raw: &str) -> Result<Level, NookError> {
        raw.trim()
            .parse::<Level>()
            .map_err(NookError::UnknownLogLevel)
    }

    /// The lowercase name the log store and the log viewer keep.
    fn stored_level(level: Level) -> &'static str {
        match level {
            Level::ERROR => "error",
            Level::WARN => "warn",
            Level::INFO => "info",
            Level::DEBUG => "debug",
            Level::TRACE => "trace",
        }
    }
}

/// Push an entry onto the write-behind queue.
/// Named values required by `LoggerState::console_echo`.
#[derive(Clone, Copy)]
pub(crate) struct LoggerConsoleEcho<'a> {
    pub(crate) level: &'a str,
    pub(crate) scope: &'a str,
    pub(crate) message: &'a str,
    pub(crate) data: &'a LogMetadata,
}

/// Named values required by `LoggerState::dump_entries`.
pub(crate) struct LoggerDumpEntries {
    pub(crate) min_level: LogThreshold,
    pub(crate) limit: LogPageLimit,
    pub(crate) offset: u32,
}

/// Named values required by `LoggerState::log_record_entry`.
pub(crate) struct LoggerLogRecordEntry<'a> {
    pub(crate) level: &'a str,
    pub(crate) scope: &'a str,
    pub(crate) message: &'a str,
    pub(crate) data: LogMetadata,
}

/// Named values required by `LoggerState::log_dump_page`.
pub(crate) struct LoggerPage {
    pub(crate) min_level: String,
    pub(crate) limit: u32,
    pub(crate) offset: u32,
}

impl LoggerState {
    fn queue(entry: LogEntry) {
        LOGGER.with(|logger| logger.borrow_mut().pending.push(entry));
    }
}

/// Echo one entry to the console via the JS bridge (original console methods).
impl LoggerState {
    fn console_echo(request: LoggerConsoleEcho<'_>) {
        let LoggerConsoleEcho {
            level,
            scope,
            message,
            data,
        } = request;
        let text = match data {
            LogMetadata::Json(data) => format!("[{scope}] {message} {data}"),
            LogMetadata::NoFields => format!("[{scope}] {message}"),
        };
        drop(console_echo_js(level, &text));
    }
}

#[derive(strum::EnumString)]
#[strum(serialize_all = "lowercase")]
enum ReservedLogField {
    Message,
    Scope,
}

/// Collects the `message`, an optional `scope` field, and any remaining fields
/// (rendered as a JSON object) from a `tracing` event.
#[derive(Default)]
struct FieldVisitor {
    message: String,
    scope: LogScope,
    fields: Vec<(String, String)>,
}

impl FieldVisitor {
    fn push(&mut self, name: &str, value: String) {
        match name.parse::<ReservedLogField>() {
            Ok(ReservedLogField::Message) => self.message = value,
            Ok(ReservedLogField::Scope) => self.scope = LogScope::Explicit(value),
            Err(_) => self.fields.push((name.to_owned(), value)),
        }
    }
}

impl From<&FieldVisitor> for LogMetadata {
    fn from(visitor: &FieldVisitor) -> Self {
        if visitor.fields.is_empty() {
            return Self::NoFields;
        }
        // All tracing fields have already been rendered to strings.
        let mut metadata: Map<String, Value> = visitor
            .fields
            .iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect();
        // The previous ordered map sorted keys and kept the last value.
        metadata.sort_keys();
        Self::Json(Value::Object(metadata).to_string())
    }
}

impl Visit for FieldVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        self.push(field.name(), value.to_owned());
    }

    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        self.push(field.name(), format!("{value:?}"));
    }
}

/// `tracing` layer that turns each event into a persisted [`LogEntry`] and
/// echoes it to the console. Level gating is handled by the global reload
/// filter installed above this layer, so no re-check is needed here.
struct IndexedDbLayer;

impl<S: tracing::Subscriber> Layer<S> for IndexedDbLayer {
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        let meta = event.metadata();
        let mut visitor = FieldVisitor::default();
        event.record(&mut visitor);

        let level = LogEntry::stored_level(*meta.level());
        let scope = match &visitor.scope {
            LogScope::EventTarget => meta.target().to_owned(),
            LogScope::Explicit(scope) => scope.clone(),
        };
        let data = LogMetadata::from(&visitor);

        LoggerState::console_echo(LoggerConsoleEcho {
            level,
            scope: &scope,
            message: &visitor.message,
            data: &data,
        });
        LoggerState::queue(LogEntry {
            ts: LogEntry::now_iso(),
            level: level.to_owned(),
            scope,
            message: visitor.message,
            data,
        });
    }
}

impl LoggerState {
    async fn logs_db() -> Result<rexie::Rexie, NookError> {
        Rexie::builder(LOG_DB_NAME)
            .version(1)
            .add_object_store(ObjectStore::new(LOG_STORE).auto_increment(true))
            .build()
            .await
            .map_err(|error| LogStoreError::Open(error.into()))
            .map_err(Into::into)
    }
}

impl LoggerState {
    async fn flush_pending() -> Result<(), NookError> {
        let batch: Vec<LogEntry> =
            LOGGER.with(|logger| mem::take(&mut logger.borrow_mut().pending));
        if batch.is_empty() {
            return Ok(());
        }

        let db = LoggerState::logs_db().await?;
        let transaction = db
            .transaction(&[LOG_STORE], TransactionMode::ReadWrite)
            .map_err(|error| LogStoreError::Transaction(error.into()))?;
        let store = transaction
            .store(LOG_STORE)
            .map_err(|error| LogStoreError::Store(error.into()))?;

        for entry in &batch {
            let value = serde_wasm_bindgen::to_value(entry)
                .map_err(|error| LogStoreError::Encode(error.into()))?;
            store
                .add(&value, None)
                .await
                .map_err(|error| LogStoreError::Append(error.into()))?;
        }

        let count = store
            .count(None)
            .await
            .map_err(|error| LogStoreError::Count(error.into()))?;
        if count > LOG_MAX_ENTRIES + LOG_TRIM_SLACK {
            let excess = count - LOG_MAX_ENTRIES;
            let keys = store
                .get_all_keys(None, Some(excess))
                .await
                .map_err(|error| LogStoreError::Keys(error.into()))?;
            for key in keys {
                store
                    .delete(key)
                    .await
                    .map_err(|error| LogStoreError::Trim(error.into()))?;
            }
        }

        LogStoreError::require_commit(transaction.done().await)?;
        Ok(())
    }
}

impl LoggerState {
    async fn dump_entries(request: LoggerDumpEntries) -> Result<Vec<LogEntry>, NookError> {
        let LoggerDumpEntries {
            min_level,
            limit,
            offset,
        } = request;
        LoggerState::flush_pending().await?;

        let db = LoggerState::logs_db().await?;
        let transaction = db
            .transaction(&[LOG_STORE], TransactionMode::ReadOnly)
            .map_err(|error| LogStoreError::Transaction(error.into()))?;
        let store = transaction
            .store(LOG_STORE)
            .map_err(|error| LogStoreError::Store(error.into()))?;
        let values = store
            .get_all(None, None)
            .await
            .map_err(|error| LogStoreError::Read(error.into()))?;
        LogStoreError::require_commit(transaction.done().await)?;

        let filtered = min_level.admitted(
            values
                .into_iter()
                .map(from_value::<LogEntry>)
                .map(StoredLogRow::from)
                .filter_map(|row| match row {
                    StoredLogRow::Readable(entry) => Some(entry),
                    StoredLogRow::Malformed => None,
                })
                .collect(),
        )?;

        // Paginate from the newest end: `offset` skips the most recent entries,
        // `limit` caps how many older ones follow.
        let offset = offset as usize;
        let len = filtered.len();
        let end = len.saturating_sub(offset);
        let start = match limit {
            LogPageLimit::Limited(limit) => end.saturating_sub(limit as usize),
            LogPageLimit::AllEntries => 0,
        };
        filtered
            .get(start..end)
            .map(<[LogEntry]>::to_vec)
            .ok_or_else(|| NookError::Database("Log page bounds were invalid.".to_owned()))
    }
}

/// Install the global `tracing` subscriber (once). Wires a reloadable level
/// filter and the `aws_sigv4` silencer -> [`IndexedDbLayer`] -> `tracing-web`
/// performance timeline layer,
/// and stashes a setter so [`log_set_level`] can move the filter at runtime.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn log_init() {
    LoggerState::log_init();
}
impl LoggerState {
    fn log_init() {
        if INIT_DONE.with(Cell::get) {
            return;
        }
        INIT_DONE.with(|done| done.set(true));

        let active = LOGGER.with(|logger| logger.borrow().level);
        let (filter, handle) = ReloadLayer::new(LevelFilter::from_level(active));

        let perf = tracing_web::performance_layer().with_details_from_fields(DefaultFields::new());
        // The S3 signer traces every request it signs, URL included; none of
        // its events reaches the console or the log store at any level.
        let quiet_signer = Targets::new()
            .with_default(LevelFilter::TRACE)
            .with_target("aws_sigv4", LevelFilter::OFF);

        let subscriber = Registry::default()
            .with(filter)
            .with(quiet_signer)
            .with(IndexedDbLayer)
            .with(perf);

        // Ignore an existing default (e.g. across HMR reloads); the INIT_DONE guard
        // already prevents re-entrancy on this thread.
        if subscriber::set_global_default(subscriber).is_ok() {
            let setter =
                Box::new(move |level: LevelFilter| handle.modify(|current| *current = level));
            LOGGER.with(|logger| {
                logger.borrow_mut().set_filter = LogFilterInstallation::Installed(setter);
            });
        }
    }
}

/// Set the active log level (`error` | `warn` | `info` | `debug` | `trace`).
/// Moves the global `tracing` filter and the level used by the web-layer gate.
/// Entries below this level are neither echoed nor persisted.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn log_set_level(level: &str) -> Result<(), crate::NookRejection> {
    Ok(LoggerState::log_set_level(level)?)
}
impl LoggerState {
    /// An unknown level changes nothing and is refused.
    fn log_set_level(level: &str) -> Result<(), NookError> {
        let level = LogEntry::parse_level(level)?;
        LOGGER.with(|logger| {
            let mut state = logger.borrow_mut();
            if let LogFilterInstallation::Installed(set_filter) = &state.set_filter {
                set_filter(LevelFilter::from_level(level))?;
            }
            state.level = level;
            Ok(())
        })
    }
}

/// Return the active log level as a lowercase string.
#[wasm_bindgen]
#[must_use]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn log_get_level() -> String {
    LoggerState::log_get_level()
}
impl LoggerState {
    fn log_get_level() -> String {
        LOGGER.with(|logger| LogEntry::stored_level(logger.borrow().level).to_owned())
    }
}

/// Record one log entry from the web layer (persist-only). Dropped when below
/// the active level; the web layer owns console echo, so nothing is printed
/// here. Otherwise queued for the next [`log_flush`]. An unknown level is
/// refused, not recorded as another.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn log_record(level: &str, scope: &str, message: &str) -> Result<(), crate::NookRejection> {
    Ok(LoggerState::log_record_entry(LoggerLogRecordEntry {
        level,
        scope,
        message,
        data: LogMetadata::NoFields,
    })?)
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub fn log_record_with_data(
    level: &str,
    scope: &str,
    message: &str,
    data: String,
) -> Result<(), crate::NookRejection> {
    Ok(LoggerState::log_record_entry(LoggerLogRecordEntry {
        level,
        scope,
        message,
        data: LogMetadata::Json(data),
    })?)
}

impl LoggerState {
    fn log_record_entry(request: LoggerLogRecordEntry<'_>) -> Result<(), NookError> {
        let LoggerLogRecordEntry {
            level,
            scope,
            message,
            data,
        } = request;
        let level = LogEntry::parse_level(level)?;
        let active = LOGGER.with(|logger| logger.borrow().level);
        // `tracing` orders more verbose levels as greater.
        match level.cmp(&active) {
            Ordering::Greater => {}
            Ordering::Less | Ordering::Equal => LoggerState::queue(LogEntry {
                ts: LogEntry::now_iso(),
                level: LogEntry::stored_level(level).to_owned(),
                scope: scope.to_owned(),
                message: message.to_owned(),
                data,
            }),
        }
        Ok(())
    }
}

/// Flush the in-memory queue to `IndexedDB`. Called on an interval by the web
/// layer; safe to call concurrently (each call drains the current batch).
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn log_flush() -> Result<(), crate::NookRejection> {
    LoggerState::log_flush().await.map_err(Into::into)
}
impl LoggerState {
    async fn log_flush() -> Result<(), crate::NookError> {
        LoggerState::flush_pending().await?;
        Ok(())
    }
}

/// Read persisted entries (oldest first), filtered by minimum level and
/// paginated from the newest end. Returns an array of
/// `{ ts, level, scope, message, data? }`.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn log_dump() -> Result<NookLogEntries, crate::NookRejection> {
    LoggerState::log_dump().await.map_err(Into::into)
}
impl LoggerState {
    async fn log_dump() -> Result<NookLogEntries, crate::NookError> {
        let entries = LoggerState::dump_entries(LoggerDumpEntries {
            min_level: LogThreshold::AllLevels,
            limit: LogPageLimit::AllEntries,
            offset: 0,
        })
        .await?;
        Ok(NookLogEntries(entries))
    }
}

#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        raw_numeric_public_api,
        reason = "FFI boundary: accepts log pagination limits and offsets as JavaScript Number scalars"
    )
)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn log_dump_page(
    min_level: String,
    limit: u32,
    offset: u32,
) -> Result<NookLogEntries, crate::NookRejection> {
    LoggerState::log_dump_page(LoggerPage {
        min_level,
        limit,
        offset,
    })
    .await
    .map_err(Into::into)
}
impl LoggerState {
    async fn log_dump_page(request: LoggerPage) -> Result<NookLogEntries, crate::NookError> {
        let LoggerPage {
            min_level,
            limit,
            offset,
        } = request;
        let entries = LoggerState::dump_entries(LoggerDumpEntries {
            min_level: LogThreshold::Minimum(LogEntry::parse_level(&min_level)?),
            limit: LogPageLimit::Limited(limit),
            offset,
        })
        .await?;
        Ok(NookLogEntries(entries))
    }
}

/// Total number of persisted log entries (after flushing the queue).
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(
        raw_numeric_public_api,
        reason = "FFI boundary: projects the persisted log count as a JavaScript Number scalar"
    )
)]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn log_count() -> Result<u32, crate::NookRejection> {
    LoggerState::log_count().await.map_err(Into::into)
}
impl LoggerState {
    async fn log_count() -> Result<u32, crate::NookError> {
        LoggerState::flush_pending().await?;
        let db = LoggerState::logs_db().await?;
        let transaction = db
            .transaction(&[LOG_STORE], TransactionMode::ReadOnly)
            .map_err(|error| LogStoreError::Transaction(error.into()))?;
        let store = transaction
            .store(LOG_STORE)
            .map_err(|error| LogStoreError::Store(error.into()))?;
        let count = store
            .count(None)
            .await
            .map_err(|error| LogStoreError::Count(error.into()))?;
        LogStoreError::require_commit(transaction.done().await)?;
        Ok(count)
    }
}

/// Drop the in-memory queue and clear the persisted log store.
#[wasm_bindgen]
#[cfg_attr(
    dylint_lib = "nook_domain_api",
    expect(unowned_function, reason = "FFI boundary: wasm-bindgen export")
)]
pub async fn log_clear() -> Result<(), crate::NookRejection> {
    LoggerState::log_clear().await.map_err(Into::into)
}
impl LoggerState {
    async fn log_clear() -> Result<(), crate::NookError> {
        LOGGER.with(|logger| logger.borrow_mut().pending.clear());
        let db = LoggerState::logs_db().await?;
        let transaction = db
            .transaction(&[LOG_STORE], TransactionMode::ReadWrite)
            .map_err(|error| LogStoreError::Transaction(error.into()))?;
        let store = transaction
            .store(LOG_STORE)
            .map_err(|error| LogStoreError::Store(error.into()))?;
        store
            .clear()
            .await
            .map_err(|error| LogStoreError::Clear(error.into()))?;
        LogStoreError::require_commit(transaction.done().await)?;
        Ok(())
    }
}

impl LoggerState {
    pub(crate) async fn clear_logs_db() -> Result<(), NookError> {
        LOGGER.with(|logger| logger.borrow_mut().pending.clear());
        let db = LoggerState::logs_db().await?;
        let transaction = db
            .transaction(&[LOG_STORE], TransactionMode::ReadWrite)
            .map_err(|error| LogStoreError::ClearTransaction(error.into()))?;
        transaction
            .store(LOG_STORE)
            .map_err(|error| LogStoreError::ClearStore(error.into()))?
            .clear()
            .await
            .map_err(|error| LogStoreError::Clear(error.into()))?;
        transaction
            .done()
            .await
            .and_then(NookDatabase::require_commit)
            .map_err(|error| LogStoreError::ClearCompletion(error.into()))?;
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
mod browser_tests {
    use super::*;
    use wasm_bindgen_test::*;

    wasm_bindgen_test_configure!(run_in_browser);

    #[wasm_bindgen_test]
    async fn logger_persists_filters_pages_and_clears_entries() -> Result<(), crate::NookRejection>
    {
        log_clear().await?;
        log_set_level("debug")?;
        assert_eq!(log_get_level(), "debug");

        log_record("trace", "filtered", "not persisted")?;
        log_record("info", "sync", "started")?;
        log_record_with_data("warn", "sync", "retrying", r#"{"attempt":2}"#.to_owned())?;
        log_flush().await?;

        assert_eq!(log_count().await?, 2);
        let entries = log_dump().await?.to_array()?;
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].to_rust()?.level, "info");
        assert_eq!(entries[1].to_rust()?.level, "warn");

        let page = log_dump_page("warn".to_owned(), 1, 0).await?.to_array()?;
        assert_eq!(page.len(), 1);
        assert_eq!(page[0].to_rust()?.message, "retrying");

        log_clear().await?;
        assert_eq!(log_count().await?, 0);
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn damaged_rows_do_not_hide_valid_log_entries() -> Result<(), crate::NookRejection> {
        log_clear().await?;
        log_set_level("info")?;
        log_record("info", "test", "before")?;
        log_flush().await?;
        let db = LoggerState::logs_db().await?;
        let tx = db
            .transaction(&[LOG_STORE], TransactionMode::ReadWrite)
            .map_err(|error| LogStoreError::Transaction(error.into()))?;
        let store = tx
            .store(LOG_STORE)
            .map_err(|error| LogStoreError::Store(error.into()))?;
        store
            .add(&"private malformed row".into(), None)
            .await
            .map_err(|error| LogStoreError::Append(error.into()))?;
        LogStoreError::require_commit(tx.done().await)?;
        log_record("info", "test", "after")?;
        log_flush().await?;
        assert_eq!(log_count().await?, 3);
        let entries = log_dump().await?.to_array()?;
        let [first, last] = entries.as_slice() else {
            return Err(NookError::invariant("expected two readable log entries").into());
        };
        assert_eq!(first.to_rust()?.message, "before");
        assert_eq!(last.to_rust()?.message, "after");
        log_clear().await?;
        Ok(())
    }

    #[wasm_bindgen_test]
    async fn unknown_levels_are_refused_at_every_export() -> Result<(), crate::NookRejection> {
        log_set_level("info")?;
        assert!(log_set_level("verbose").is_err());
        assert_eq!(log_get_level(), "info");
        assert!(log_record("verbose", "scope", "message").is_err());
        assert!(log_record_with_data("verbose", "scope", "message", "{}".to_owned()).is_err());
        assert!(log_dump_page("verbose".to_owned(), 1, 0).await.is_err());
        Ok(())
    }
}

#[cfg(all(test, target_arch = "wasm32"))]
mod tests {
    use super::*;
    use nook_core::{EngineFailure, LocalStoreFailure, NookFailure};
    use std::{error::Error, str::FromStr};
    use wasm_bindgen_test::wasm_bindgen_test;

    fn entry(level: &str) -> LogEntry {
        LogEntry {
            ts: IsoTimestamp::from_trusted("2026-11-01T00:00:00.000Z".to_owned()),
            level: level.to_owned(),
            scope: "test".to_owned(),
            message: level.to_owned(),
            data: LogMetadata::NoFields,
        }
    }

    #[wasm_bindgen_test]
    fn aborted_log_reads_preserve_the_store_failure() -> anyhow::Result<()> {
        use anyhow::Context as _;
        let Err(aborted) = LogStoreError::require_commit(Ok(TransactionResult::Aborted)) else {
            anyhow::bail!("aborted log transaction reported success");
        };
        let error = NookError::from(aborted);
        let store = error.source().context("missing log operation")?;
        assert!(store.is::<LogStoreError>());
        let driver = store.source().context("missing driver cause")?;
        assert!(driver.is::<BrowserStoreFailure>());
        assert_eq!(
            NookFailure::from(&error),
            NookFailure::LocalStore(LocalStoreFailure::Transaction)
        );
        Ok(())
    }

    #[wasm_bindgen_test]
    fn levels_parse_by_name_in_any_case_or_by_tracing_number() -> anyhow::Result<()> {
        assert_eq!(LogEntry::parse_level(" Warn ")?, Level::WARN);
        assert_eq!(LogEntry::parse_level("TRACE")?, Level::TRACE);
        // `tracing` also reads "1" (error) to "5" (trace).
        assert_eq!(LogEntry::parse_level("1")?, Level::ERROR);
        assert_eq!(LogEntry::parse_level("5")?, Level::TRACE);
        for unknown in ["verbose", "", "0", "6", "warning"] {
            let Err(failure) = LogEntry::parse_level(unknown) else {
                anyhow::bail!("unexpectedly accepted an unknown log level");
            };
            assert!(matches!(failure, NookError::UnknownLogLevel(_)));
            assert!(
                failure
                    .source()
                    .is_some_and(<dyn Error + 'static>::is::<<Level as FromStr>::Err>)
            );
            assert_eq!(
                NookFailure::from(&failure),
                NookFailure::Engine(EngineFailure::Input)
            );
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn metadata_preserves_order_escaping_and_the_last_value() -> anyhow::Result<()> {
        let mut fields = FieldVisitor::default();
        assert!(matches!(LogMetadata::from(&fields), LogMetadata::NoFields));
        fields.push("z", "old".to_owned());
        fields.push("a", "a\"b".to_owned());
        fields.push("z", "new".to_owned());
        let LogMetadata::Json(json) = LogMetadata::from(&fields) else {
            anyhow::bail!("missing metadata");
        };
        assert_eq!(json, r#"{"a":"a\"b","z":"new"}"#);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn each_level_is_stored_by_its_lowercase_name() -> anyhow::Result<()> {
        for name in ["error", "warn", "info", "debug", "trace"] {
            assert_eq!(LogEntry::stored_level(LogEntry::parse_level(name)?), name);
        }
        Ok(())
    }

    #[wasm_bindgen_test]
    fn a_minimum_keeps_its_level_and_the_less_verbose_ones() -> anyhow::Result<()> {
        let entries: Vec<LogEntry> = ["error", "warn", "info", "debug", "trace"]
            .into_iter()
            .map(entry)
            .collect();
        let kept = LogThreshold::Minimum(Level::INFO).admitted(entries.clone())?;
        let levels: Vec<&str> = kept.iter().map(|kept| kept.level.as_str()).collect();
        assert_eq!(levels, ["error", "warn", "info"]);
        assert_eq!(LogThreshold::AllLevels.admitted(entries)?.len(), 5);
        Ok(())
    }

    #[wasm_bindgen_test]
    fn an_entry_with_an_unknown_stored_level_fails_the_read() {
        let entries = vec![entry("info"), entry("verbose")];
        assert!(matches!(
            LogThreshold::AllLevels.admitted(entries),
            Err(NookError::UnknownLogLevel(_))
        ));
    }
}
