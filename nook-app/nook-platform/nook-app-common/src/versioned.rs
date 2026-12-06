//! Stable release-registry identity for a persisted Rust struct or enum.

use std::any::type_name;

/// An independently versioned persisted object. Its identifier survives Rust renames.
pub trait Versioned: Sized + 'static {
    const ID: &'static str;
    const VERSION: &'static str;

    #[must_use]
    fn descriptor() -> VersionedObject {
        VersionedObject {
            id: Self::ID,
            version: Self::VERSION,
            rust_type: type_name::<Self>(),
        }
    }
}

/// The compiler supplies the qualified type name when the per-crate registry invokes the trait.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct VersionedObject {
    pub id: &'static str,
    pub version: &'static str,
    pub rust_type: &'static str,
}
