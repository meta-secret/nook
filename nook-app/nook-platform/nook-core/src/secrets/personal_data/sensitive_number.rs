//! Masked projections of card, document, and account numbers.

/// A number whose list and default-detail projections reveal only a short tail.
///
/// The visible tail is at most four characters and never more than half of the
/// number, so short document numbers are not disclosed in full by a list row.
#[derive(Clone, Copy, derive_more::From)]
pub(crate) struct SensitiveNumber<'a> {
    number: &'a str,
}

const MASK: &str = "••••";
const MAX_VISIBLE_TAIL: usize = 4;

impl SensitiveNumber<'_> {
    /// Last visible characters for safe list display (`4242`).
    pub(crate) fn last4(self) -> String {
        let characters = self.number.chars().count();
        let visible = MAX_VISIBLE_TAIL.min(characters / 2);
        self.number.chars().skip(characters - visible).collect()
    }

    /// Masked number for collapsed UI (`•••• 4242`).
    pub(crate) fn masked(self) -> String {
        SensitiveNumber::masked_tail(&self.last4())
    }

    /// Mask an already-projected tail (`•••• 4242`, or `••••` without a tail).
    pub(crate) fn masked_tail(last4: &str) -> String {
        match last4 {
            "" => MASK.to_owned(),
            _ => format!("{MASK} {last4}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SensitiveNumber;

    #[test]
    fn short_numbers_reveal_at_most_half() {
        assert_eq!(SensitiveNumber::from("AB1234").last4(), "234");
        assert_eq!(SensitiveNumber::from("1234").last4(), "34");
        assert_eq!(SensitiveNumber::from("7").last4(), "");
        assert_eq!(SensitiveNumber::from("7").masked(), "••••");
        assert_eq!(SensitiveNumber::from("").masked(), "••••");
    }
}
