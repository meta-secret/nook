//! Stable release-registry identity for a persisted Rust struct or enum.

use std::any::type_name;

/// An independently versioned persisted object. Its identifier survives Rust renames.
///
/// A crate's list cannot include an ordinary type without a declaration.
///
/// ```compile_fail
/// use nook_app_common::Versioned;
/// struct Transient;
/// let _ = Transient::descriptor();
/// ```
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
    id: &'static str,
    version: &'static str,
    rust_type: &'static str,
}

impl VersionedObject {
    #[must_use]
    pub const fn id(self) -> &'static str {
        self.id
    }

    #[must_use]
    pub const fn version(self) -> &'static str {
        self.version
    }

    #[must_use]
    pub const fn rust_type(self) -> &'static str {
        self.rust_type
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ExampleRecord;

    impl Versioned for ExampleRecord {
        const ID: &'static str = "example.record";
        const VERSION: &'static str = "2";
    }

    #[test]
    fn descriptor_carries_the_persisted_identity_and_concrete_rust_type() {
        let descriptor = ExampleRecord::descriptor();
        assert_eq!(descriptor.id(), "example.record");
        assert_eq!(descriptor.version(), "2");
        assert_eq!(descriptor.rust_type(), type_name::<ExampleRecord>());
    }
}
