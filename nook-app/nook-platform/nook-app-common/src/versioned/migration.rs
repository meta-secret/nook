//! Keep the decoded family bound to the selected route. A migration to the
//! same version returns the original value without invoking a converter.
use super::{Current, Migration, MigrationError, ObjectVersion, VersionFamily, Versioned};
use std::cmp::Ordering;

enum Route<F> {
    Unchanged(F),
    Forward(ForwardMigration<F>),
}

struct ForwardMigration<F> {
    source: F,
    target: ObjectVersion,
}

impl Migration {
    pub(super) fn resolve<F: VersionFamily>(self, value: F) -> Result<F, MigrationError> {
        match self.route(value)? {
            Route::Unchanged(value) => Ok(value),
            Route::Forward(upgrade) => upgrade.run(),
        }
    }

    fn route<F: VersionFamily>(self, value: F) -> Result<Route<F>, MigrationError> {
        let actual = value.version();
        match actual.cmp(&self.from) {
            Ordering::Equal => {}
            Ordering::Less | Ordering::Greater => {
                return Err(MigrationError::SourceMismatch {
                    declared: self.from,
                    actual,
                });
            }
        }
        match self.to.cmp(&Current::<F>::VERSION) {
            Ordering::Greater => return Err(MigrationError::Unsupported(self)),
            Ordering::Less | Ordering::Equal => {}
        }
        match actual.cmp(&self.to) {
            Ordering::Equal => Ok(Route::Unchanged(value)),
            Ordering::Greater => Err(MigrationError::Unsupported(self)),
            Ordering::Less => Ok(Route::Forward(ForwardMigration {
                source: value,
                target: self.to,
            })),
        }
    }
}

impl<F: VersionFamily> ForwardMigration<F> {
    fn run(self) -> Result<F, MigrationError> {
        let Self { source, target } = self;
        let from = source.version();
        let mut previous = from;
        let mut value = source;
        loop {
            value = value.advance();
            let actual = value.version();
            match actual.cmp(&previous) {
                Ordering::Greater => {}
                Ordering::Less | Ordering::Equal => {
                    return Err(MigrationError::TargetMismatch {
                        requested: target,
                        actual,
                    });
                }
            }
            match actual.cmp(&target) {
                Ordering::Equal => return Ok(value),
                Ordering::Greater => {
                    return Err(MigrationError::Unsupported(Migration { from, to: target }));
                }
                Ordering::Less => previous = actual,
            }
        }
    }
}
