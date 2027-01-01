//! Only a production writer transition can produce a candidate for staging.
use super::{
    VaultGenerationFormatV1 as Format, VaultGenerationImage as Image,
    VaultGenerationMigrationError as Error,
};

/// The source and destination are fixed by the compiled format lineage.
#[derive(Clone, Copy)]
pub struct VaultMigrationPlan {
    source: Format,
    destination: Format,
}

impl Format {
    pub fn migration_to(self, destination: Self) -> Result<VaultMigrationPlan, Error> {
        match (self, destination) {
            (Self::Baseline, Self::Isolated)
                if destination.predecessor() == Some(self)
                    && Self::ORDERED == [Self::Baseline, Self::Isolated] =>
            {
                Ok(VaultMigrationPlan {
                    source: self,
                    destination,
                })
            }
            (Self::Baseline | Self::Isolated, Self::Baseline | Self::Isolated) => {
                Err(Error::InvalidPath)
            }
        }
    }
}

/// Layout and outbox policy have passed on this exact source image.
struct AdmittedBaseline<'a>(&'a Image);

impl<'a> TryFrom<&'a Image> for AdmittedBaseline<'a> {
    type Error = Error;

    fn try_from(original: &'a Image) -> Result<Self, Error> {
        original.validate_layout()?;
        Ok(Self(original))
    }
}

pub(super) enum VaultGenerationChange {
    Preserved,
    Converted(Image),
}

/// The unchanged branch still requires successful target admission.
/// Callers cannot substitute a different source for the preserved bytes.
pub struct VerifiedVaultGeneration<'a> {
    plan: VaultMigrationPlan,
    original: &'a Image,
    change: VaultGenerationChange,
}

impl VerifiedVaultGeneration<'_> {
    #[must_use]
    pub fn candidate(&self) -> &Image {
        match &self.change {
            VaultGenerationChange::Preserved => self.original,
            VaultGenerationChange::Converted(converted) => converted,
        }
    }

    #[must_use]
    pub const fn source(&self) -> Format {
        self.plan.source
    }

    #[must_use]
    pub const fn destination(&self) -> Format {
        self.plan.destination
    }
}

impl VaultMigrationPlan {
    /// Consent requires the same verified candidate as execution.
    pub fn validate_source(&self, original: &Image) -> Result<(), Error> {
        self.execute(original).map(drop)
    }

    pub fn execute<'source>(
        &self,
        original: &'source Image,
    ) -> Result<VerifiedVaultGeneration<'source>, Error> {
        AdmittedBaseline::try_from(original)?.isolate(*self)
    }
}

impl<'a> AdmittedBaseline<'a> {
    fn isolate(self, plan: VaultMigrationPlan) -> Result<VerifiedVaultGeneration<'a>, Error> {
        let original = self.0;
        let change = original.isolate_baseline()?;
        let replacement = match &change {
            VaultGenerationChange::Preserved => original,
            VaultGenerationChange::Converted(converted) => converted,
        };
        original.verify_isolated_browser_storage(replacement)?;
        Ok(VerifiedVaultGeneration {
            plan,
            original,
            change,
        })
    }
}

impl Image {
    fn verify_isolated_browser_storage(&self, isolated: &Self) -> Result<(), Error> {
        // Only occupied values can be replaced. Validate all current bindings,
        // including event IDs and directory membership, before staging.
        isolated.validate_migration()?;
        for store in super::VaultGenerationStore::ALL {
            if !self
                .rows(store)
                .map(|(key, _)| key)
                .eq(isolated.rows(store).map(|(key, _)| key))
            {
                return Err(Error::ImageMismatch);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VaultGenerationStore;
    use std::ptr;

    #[test]
    fn only_the_published_forward_edge_can_stage_a_generation() -> anyhow::Result<()> {
        let plan = Format::Baseline.migration_to(Format::Isolated)?;
        let stores: super::super::ScannedStores = VaultGenerationStore::ALL
            .into_iter()
            .map(|store| (store, Vec::new()))
            .collect();
        let empty = Image::try_from(stores)?;
        let verified = plan.execute(&empty)?;
        assert_eq!(verified.source(), Format::Baseline);
        assert_eq!(verified.destination(), Format::Isolated);
        assert!(ptr::eq(verified.candidate(), &raw const empty));
        assert!(matches!(
            Format::Baseline.migration_to(Format::Baseline),
            Err(Error::InvalidPath)
        ));
        assert!(matches!(
            Format::Isolated.migration_to(Format::Isolated),
            Err(Error::InvalidPath)
        ));
        assert!(matches!(
            Format::Isolated.migration_to(Format::Baseline),
            Err(Error::InvalidPath)
        ));
        Ok(())
    }
}
