//! Backend-specific storage adapters used by the session manager.
//!
//! Each submodule fronts one of the providers the web layer can pick via
//! `nook_core::StorageMode`. New backends (S3, IPFS, …) become new
//! submodules with the same async function shape.

use error::StoreOperation;
use rexie::{Error as RexieError, ObjectStore, Rexie, TransactionMode, TransactionResult};

use crate::NookError;
use generation::GenerationDatabase;
use std::{cell::RefCell, ops::Deref, rc::Rc};

/// A cold provider must establish its inventory under fresh authorization.
/// Available evidence is only a cursor for a follow-up authenticated probe.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) enum ResumeRevision {
    #[default]
    Cold,
    Available(nook_core::Sha256Hex),
}

/// Each native cursor has distinct account and scope checks.
pub(crate) enum GitHubResume {
    Cold,
    Available(github_events::GitHubCheckpointVersions),
}

pub(crate) enum DriveResume {
    Cold,
    Available(drive_events::DriveCheckpoint),
}

pub(crate) enum ICloudResume {
    Cold,
    Available(icloud::ICloudCheckpoint),
}

pub(crate) enum CheckpointDevice {
    Unavailable,
    Unlocked(nook_core::AppKey),
}

mod browser_failure;
mod error;
pub use browser_failure::BrowserStoreFailure;
pub use error::StorageError;
pub(crate) mod auth_providers;
pub(crate) mod checked_event_write;
pub(crate) mod cloud_floor;
pub(crate) mod device_access;
pub(crate) mod drive;
pub(crate) mod drive_events;
pub(crate) mod drive_namespace;
pub(crate) mod drive_shared;
pub(crate) mod event_db;
pub(crate) mod event_store;
pub(crate) mod extension_state;
pub(crate) mod generation;
pub(crate) mod github;
pub(crate) mod github_events;
pub(crate) mod icloud;
pub(crate) mod indexed_db;
pub(crate) mod keyring;
pub(crate) mod keyring_log;
pub(crate) mod local_folder;
mod omittable_list;
pub(crate) mod opened_location;
pub(crate) mod provider_request;
pub(crate) mod provider_vault_listing;
pub(crate) mod remote_event;
pub(crate) mod s3;
pub(crate) mod session;

thread_local! {
    /// IndexedDB can dispatch a queued version-change callback after an async
    /// opener resolves. Keep cold-start handles alive so wasm-bindgen never
    /// receives that callback after its Rust closure has been dropped.
    static NOOK_DATABASE_CONNECTIONS: RefCell<Vec<Rc<rexie::Rexie>>> = const {
        RefCell::new(Vec::new())
    };
}

/// Open database capability. The retained connection owns transaction access.
#[derive(Clone)]
pub(crate) struct NookDatabase {
    connection: Rc<Rexie>,
}

impl Deref for NookDatabase {
    type Target = Rexie;
    fn deref(&self) -> &Self::Target {
        &self.connection
    }
}

impl NookDatabase {
    /// Rexie reports an abort as a completed transaction even when the last request succeeded.
    pub(crate) fn require_commit(outcome: TransactionResult) -> rexie::Result<()> {
        match outcome {
            TransactionResult::Committed => Ok(()),
            TransactionResult::Aborted => Err(RexieError::TransactioncommitFailed),
        }
    }

    pub(crate) async fn open_nook_database() -> Result<NookDatabase, NookError> {
        if crate::ConfiguredVaultApplication::simple_configured()
            && generation::SimpleGeneration::uses_isolated_layout()
        {
            return generation::SimpleGeneration::open_active().await;
        }
        GenerationConnection::from(GenerationDatabase::Baseline)
            .open()
            .await
    }
}

struct GenerationConnection<'a> {
    database: GenerationDatabase,
    name: &'a str,
}

impl GenerationConnection<'_> {
    async fn delete(self) -> Result<(), RexieError> {
        Rexie::delete(self.name).await
    }

    async fn open(self) -> Result<NookDatabase, NookError> {
        let Self { name, database } = self;
        if let Some(connection) = NOOK_DATABASE_CONNECTIONS.with(|connections| {
            connections
                .borrow()
                .iter()
                .find(|connection| connection.name() == name)
                .cloned()
        }) && connection
            .transaction(&["vault"], TransactionMode::ReadOnly)
            .is_ok()
        {
            return Ok(NookDatabase { connection });
        }

        let mut builder = Rexie::builder(name);
        for store in generation::PRODUCT_STORES {
            builder = builder.add_object_store(ObjectStore::new(store));
        }
        builder = match database {
            GenerationDatabase::Baseline => builder.version(2),
            GenerationDatabase::BaselineInspection => builder,
            GenerationDatabase::IsolatedV2 => {
                builder.add_object_store(ObjectStore::new(generation::CONTROL))
            }
        };
        let connection =
            Rc::new(builder.build().await.map_err(|source| {
                StoreOperation::CannotOpenTheVaultDatabaseVersion.failed(source)
            })?);
        let connection = NOOK_DATABASE_CONNECTIONS.with(|connections| {
            let mut connections = connections.borrow_mut();
            connections.retain(|existing| {
                existing
                    .transaction(&["vault"], TransactionMode::ReadOnly)
                    .is_ok()
            });
            if let Some(existing) = connections
                .iter()
                .find(|connection| connection.name() == name)
                .cloned()
            {
                connections.push(connection);
                existing
            } else {
                connections.push(connection.clone());
                connection
            }
        });
        Ok(NookDatabase { connection })
    }
}

#[cfg(test)]
impl NookDatabase {
    async fn reset_fixture_database() -> Result<(), NookError> {
        Rexie::delete("nook_db")
            .await
            .map_err(|source| StoreOperation::ResetFixture.failed(source))
    }
}

/// Scripted `fetch` for provider adapter tests. Each route answers one
/// request, matched by method and URL fragment in order; anything unmatched
/// gets a 404. Dropping the stub restores the browser's `fetch`.
#[cfg(all(test, target_arch = "wasm32", feature = "browser-wasm-tests"))]
pub(crate) mod fetch_stub {
    use crate::NookError;
    use js_sys::{Function, JsString, Object, Promise, Reflect};
    use std::cell::RefCell;
    use std::rc::Rc;
    use wasm_bindgen::JsCast;
    use wasm_bindgen::closure::Closure;
    use web_sys::{Request, Response, ResponseInit};

    pub(crate) struct FetchRoute {
        pub(crate) method: &'static str,
        pub(crate) url_contains: String,
        pub(crate) status: u16,
        pub(crate) body: String,
    }

    impl FetchRoute {
        pub(crate) fn ok(method: &'static str, url_contains: &str, body: &str) -> Self {
            Self {
                method,
                url_contains: url_contains.to_owned(),
                status: 200,
                body: body.to_owned(),
            }
        }

        pub(crate) fn failing(method: &'static str, url_contains: &str, status: u16) -> Self {
            Self {
                method,
                url_contains: url_contains.to_owned(),
                status,
                body: "{}".to_owned(),
            }
        }
    }

    pub(crate) struct FetchStub {
        calls: Rc<RefCell<Vec<String>>>,
        original: Function,
        _handler: Closure<dyn FnMut(Request) -> Promise>,
    }

    impl FetchStub {
        pub(crate) fn install(routes: Vec<FetchRoute>) -> Result<Self, NookError> {
            let global = js_sys::global();
            let key = JsString::from("fetch");
            let original: Function = Reflect::get(&global, &key)
                .map_err(|_exception| crate::storage::StorageError::FetchUnavailable)?
                .unchecked_into();
            let calls = Rc::new(RefCell::new(Vec::new()));
            let seen = Rc::clone(&calls);
            let routes = RefCell::new(routes);
            let handler = Closure::<dyn FnMut(Request) -> Promise>::new(move |request: Request| {
                let method = request.method();
                let url = request.url();
                seen.borrow_mut().push(format!("{method} {url}"));
                let mut routes = routes.borrow_mut();
                let matched = routes.iter().position(|route| {
                    route.method == method && url.contains(route.url_contains.as_str())
                });
                let (status, body) = match matched {
                    Some(index) => {
                        let route = routes.remove(index);
                        (route.status, route.body)
                    }
                    None => (404, "{}".to_owned()),
                };
                let init = ResponseInit::new();
                init.set_status(status);
                // A null-body status (`204`, `205`, `304`) may carry no body
                // at all, not even an empty one.
                let body = match status {
                    204 | 205 | 304 => None,
                    _ => Some(body.as_str()),
                };
                match Response::new_with_opt_str_and_init(body, &init) {
                    Ok(response) => {
                        // A constructed Response has no URL; HTTP clients read it.
                        let descriptor = Object::new();
                        if let Err(error) = Reflect::set(
                            &descriptor,
                            &JsString::from("value"),
                            &JsString::from(url),
                        )
                        .and_then(|_| {
                            Reflect::define_property(&response, &JsString::from("url"), &descriptor)
                        }) {
                            return Promise::reject(&error);
                        }
                        Promise::resolve(&response).unchecked_into::<Promise>()
                    }
                    Err(error) => Promise::reject(&error),
                }
            });
            Reflect::set(&global, &key, handler.as_ref())
                .map_err(|_exception| crate::storage::StorageError::FetchReplacement)?;
            Ok(Self {
                calls,
                original,
                _handler: handler,
            })
        }

        /// `METHOD url` of every request, in order.
        pub(crate) fn calls(&self) -> Vec<String> {
            self.calls.borrow().clone()
        }
    }

    impl Drop for FetchStub {
        fn drop(&mut self) {
            let _restored =
                Reflect::set(&js_sys::global(), &JsString::from("fetch"), &self.original);
        }
    }
}
