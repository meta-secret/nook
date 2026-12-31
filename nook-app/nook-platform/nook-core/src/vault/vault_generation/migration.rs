//! Execute compiled physical-format transitions. Release notes and archived hosts
//! are presentation metadata and do not participate in choosing executable code.
use super::{
    VaultGenerationFormatV1, VaultGenerationImage, VaultGenerationMigrationError as Error,
};

type Image = VaultGenerationImage;
type Admission = fn(&Image) -> Result<(), Error>;
type Transform = fn(&Image) -> Result<VaultGenerationChange, Error>;
type Verify = fn(&Image, &Image) -> Result<(), Error>;

/// A transform proposes a replacement or keeps the exact incoming image.
/// Neither outcome is eligible for publication before verification.
pub enum VaultGenerationChange {
    Preserved,
    Converted(Image),
}

#[derive(Clone, Copy)]
enum Transition {
    Preserve,
    Transform(Transform),
}

pub struct VaultMigrationStep<F> {
    from: F,
    to: F,
    admit: Admission,
    transition: Transition,
    verify: Verify,
}

/// The original image remains borrowed throughout. A preserving edge following
/// a conversion keeps that conversion rather than reverting to the original.
enum MigrationSource<'a> {
    Original(&'a Image),
    Converted(Image),
}

impl MigrationSource<'_> {
    fn image(&self) -> &Image {
        match self {
            Self::Original(image) => image,
            Self::Converted(image) => image,
        }
    }
}

struct AdmittedTransition<'a> {
    source: MigrationSource<'a>,
    transition: Transition,
    verify: Verify,
}

impl<'a> AdmittedTransition<'a> {
    fn execute(self) -> Result<MigrationSource<'a>, Error> {
        let before = self.source.image();
        let proposal = match self.transition {
            Transition::Preserve => VaultGenerationChange::Preserved,
            Transition::Transform(transform) => transform(before)?,
        };
        match proposal {
            VaultGenerationChange::Preserved => {
                (self.verify)(before, before)?;
                Ok(self.source)
            }
            VaultGenerationChange::Converted(after) => {
                (self.verify)(before, &after)?;
                Ok(MigrationSource::Converted(after))
            }
        }
    }
}

/// Only execution of the entire checked path produces this staging input.
/// Callers cannot substitute a different source when the path preserves bytes.
pub struct VerifiedVaultGeneration<'a>(MigrationSource<'a>);

impl VerifiedVaultGeneration<'_> {
    #[must_use]
    pub fn candidate(&self) -> &VaultGenerationImage {
        self.0.image()
    }
}

impl<F> VaultMigrationStep<F> {
    pub const fn new(from: F, to: F, admit: Admission, apply: Transform, verify: Verify) -> Self {
        Self {
            from,
            to,
            admit,
            transition: Transition::Transform(apply),
            verify,
        }
    }

    fn admit<'a>(&self, source: MigrationSource<'a>) -> Result<AdmittedTransition<'a>, Error> {
        (self.admit)(source.image())?;
        Ok(AdmittedTransition {
            source,
            transition: self.transition,
            verify: self.verify,
        })
    }

    /// Change physical namespace while keeping the historical reader's bytes.
    pub const fn preserve(from: F, to: F, admit: Admission, verify: Verify) -> Self {
        Self {
            from,
            to,
            admit,
            transition: Transition::Preserve,
            verify,
        }
    }
}

/// Only a checked, contiguous chain can execute. Every declared adjacent pair
/// has exactly one implementation; unknown, duplicate and shortcut edges fail
/// even if an alternative route would reach the requested target.
pub struct VaultMigrationPlan<'a, F> {
    steps: Vec<&'a VaultMigrationStep<F>>,
}

impl<'a, F: Copy + Eq> VaultMigrationPlan<'a, F> {
    pub fn new(
        lineage: &[F],
        registered: &'a [VaultMigrationStep<F>],
        source: F,
        target: F,
    ) -> Result<Self, Error> {
        let source = lineage
            .iter()
            .position(|f| *f == source)
            .ok_or(Error::InvalidPath)?;
        let target = lineage
            .iter()
            .position(|f| *f == target)
            .ok_or(Error::InvalidPath)?;
        if source > target
            || registered.len() + 1 != lineage.len()
            || lineage
                .iter()
                .enumerate()
                .any(|(i, f)| lineage.iter().take(i).any(|earlier| earlier == f))
        {
            return Err(Error::InvalidPath);
        }
        let mut steps = Vec::new();
        for (i, (from, to)) in lineage.iter().zip(lineage.iter().skip(1)).enumerate() {
            let step = registered
                .iter()
                .find(|step| step.from == *from && step.to == *to)
                .ok_or(Error::InvalidPath)?;
            if (source..target).contains(&i) {
                steps.push(step);
            }
        }
        Ok(Self { steps })
    }

    /// Dry-run the first transition in memory. Consent requires an admissible target.
    pub fn validate_source(&self, source: &Image) -> Result<(), Error> {
        match self.steps.first() {
            Some(step) => step
                .admit(MigrationSource::Original(source))?
                .execute()
                .map(drop),
            None => Ok(()),
        }
    }

    /// Intermediate images never become writable. The caller retains the
    /// original for its publication-time compare-and-swap. An unchanged path
    /// borrows the original without cloning the encrypted vault.
    pub fn execute<'source>(
        &self,
        original: &'source Image,
    ) -> Result<VerifiedVaultGeneration<'source>, Error> {
        let mut candidate = MigrationSource::Original(original);
        for step in &self.steps {
            candidate = step.admit(candidate)?.execute()?;
        }
        Ok(VerifiedVaultGeneration(candidate))
    }
}

impl VaultGenerationFormatV1 {
    const STEPS: &[VaultMigrationStep<Self>] = &[VaultMigrationStep::new(
        Self::Baseline,
        Self::Isolated,
        Image::validate_layout,
        Image::isolate_baseline,
        Image::verify_isolated_browser_storage,
    )];

    pub fn migration_to(self, target: Self) -> Result<VaultMigrationPlan<'static, Self>, Error> {
        VaultMigrationPlan::new(Self::ORDERED, Self::STEPS, self, target)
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
    use crate::{VaultGenerationStore, VaultGenerationValue};
    use std::collections::BTreeMap;
    use std::ptr;

    #[derive(Copy, Clone, PartialEq, Eq)]
    enum Format {
        A,
        B,
        C,
        D,
        E,
    }
    use Format::{A, B, C, D, E};

    struct Fixture;

    impl Fixture {
        const HISTORY: [Format; 5] = [A, B, C, D, E];
        const STEPS: [VaultMigrationStep<Format>; 4] = [
            VaultMigrationStep::new(
                A,
                B,
                Image::validate_migration,
                Self::append::<1>,
                Self::verify::<1>,
            ),
            VaultMigrationStep::new(
                B,
                C,
                Image::validate_migration,
                Self::append::<2>,
                Self::verify::<2>,
            ),
            VaultMigrationStep::new(
                C,
                D,
                Image::validate_migration,
                Self::append::<3>,
                Self::verify::<3>,
            ),
            VaultMigrationStep::new(
                D,
                E,
                Image::validate_migration,
                Self::append::<4>,
                Self::verify::<4>,
            ),
        ];

        fn image(bytes: Vec<u8>) -> Result<Image, Error> {
            let mut stores = VaultGenerationStore::ALL
                .into_iter()
                .map(|store| (store, Vec::new()))
                .collect::<BTreeMap<_, _>>();
            stores
                .get_mut(&VaultGenerationStore::Projections)
                .ok_or(Error::MissingStore)?
                .push(("order".into(), VaultGenerationValue::Bytes(bytes)));
            Image::from_stores(stores)
        }
        fn bytes(image: &Image) -> Result<&[u8], Error> {
            match image.rows(VaultGenerationStore::Projections).next() {
                Some(("order", VaultGenerationValue::Bytes(bytes))) => Ok(bytes),
                _ => Err(Error::InvalidRecord),
            }
        }
        fn append<const N: u8>(image: &Image) -> Result<VaultGenerationChange, Error> {
            let mut bytes = Self::bytes(image)?.to_vec();
            if bytes.len() + 1 != usize::from(N) {
                return Err(Error::InvalidRecord);
            }
            bytes.push(N);
            Self::image(bytes).map(VaultGenerationChange::Converted)
        }
        fn verify<const N: u8>(before: &Image, after: &Image) -> Result<(), Error> {
            if Self::bytes(after)?.split_last() != Some((&N, Self::bytes(before)?)) {
                return Err(Error::ImageMismatch);
            }
            Ok(())
        }
        fn corrupt(_: &Image) -> Result<VaultGenerationChange, Error> {
            Self::image(vec![99]).map(VaultGenerationChange::Converted)
        }
    }

    #[test]
    fn executes_each_adjacent_transform_and_validates_intermediate_results() -> anyhow::Result<()> {
        let source = Fixture::image(vec![])?;
        let steps = Fixture::STEPS;
        let sequence = VaultMigrationPlan::new(&Fixture::HISTORY, &steps, A, E)?;
        let upgraded = sequence.execute(&source)?;
        assert_eq!(Fixture::bytes(upgraded.candidate())?, &[1, 2, 3, 4]);
        assert!(Fixture::bytes(&source)?.is_empty());
        let later = Fixture::image(vec![1, 2])?;
        let remaining =
            VaultMigrationPlan::new(&Fixture::HISTORY, &steps, C, E)?.execute(&later)?;
        upgraded.candidate().verify(remaining.candidate())?;
        let identity = VaultMigrationPlan::new(&Fixture::HISTORY, &steps, C, C)?.execute(&later)?;
        assert!(ptr::eq(identity.candidate(), &raw const later));
        assert!(matches!(
            sequence.execute(&later),
            Err(Error::InvalidRecord)
        ));
        let mut corrupt = Fixture::STEPS;
        corrupt[1].transition = Transition::Transform(Fixture::corrupt);
        assert!(matches!(
            VaultMigrationPlan::new(&Fixture::HISTORY, &corrupt, A, E)?.execute(&source),
            Err(Error::ImageMismatch)
        ));
        Ok(())
    }

    #[test]
    fn refuses_missing_duplicate_shortcut_backward_and_unknown_path_before_execution() {
        let steps = Fixture::STEPS;
        assert!(VaultMigrationPlan::new(&Fixture::HISTORY, &steps[..3], A, E).is_err());
        assert!(VaultMigrationPlan::new(&Fixture::HISTORY, &steps, E, A).is_err());
        assert!(VaultMigrationPlan::new(&[A, B, C, D, D], &steps, A, E).is_err());
        assert!(VaultMigrationPlan::new(&[A, B, C, D], &steps[..3], A, E).is_err());
        let mut shortcut = Fixture::STEPS;
        shortcut[0].to = E;
        assert!(VaultMigrationPlan::new(&Fixture::HISTORY, &shortcut, A, E).is_err());
        let mut duplicate = Fixture::STEPS;
        duplicate[2] = VaultMigrationStep::new(
            B,
            C,
            Image::validate_migration,
            Fixture::append::<2>,
            Fixture::verify::<2>,
        );
        assert!(VaultMigrationPlan::new(&Fixture::HISTORY, &duplicate, A, E).is_err());
        let extra = [VaultMigrationStep::new(
            A,
            E,
            Image::validate_migration,
            Fixture::append::<1>,
            Fixture::verify::<1>,
        )];
        assert!(VaultMigrationPlan::new(&[A], &extra, A, A).is_err());
    }
}
