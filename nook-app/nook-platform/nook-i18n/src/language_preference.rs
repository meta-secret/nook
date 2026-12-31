//! Locale negotiation shared by the application engine and the static startup UI.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppLocale {
    English,
    Russian,
    Unsupported,
}

impl From<AppLocale> for &'static str {
    fn from(locale: AppLocale) -> Self {
        match locale {
            AppLocale::English => "en",
            AppLocale::Russian => "ru",
            AppLocale::Unsupported => "unsupported",
        }
    }
}

impl AppLocale {
    /// Stored preferences must contain a complete supported locale code.
    #[must_use]
    pub fn parse_app_locale(value: &str) -> Self {
        Self::from_stored_chars(value.chars())
    }

    pub fn from_stored_chars(mut text: impl Iterator<Item = char>) -> Self {
        match (text.next(), text.next(), text.next()) {
            (Some('e'), Some('n'), None) => Self::English,
            (Some('r'), Some('u'), None) => Self::Russian,
            _ => Self::Unsupported,
        }
    }

    #[must_use]
    pub fn resolve_app_locale_from_tag(tag: &str) -> Self {
        Self::from_tag_chars(tag.chars())
    }

    pub fn from_tag_chars(text: impl Iterator<Item = char>) -> Self {
        let mut trimmed = text.skip_while(|ch| ch.is_whitespace());
        let first = trimmed.next().map(|ch| ch.to_ascii_lowercase());
        let second = trimmed.next().map(|ch| ch.to_ascii_lowercase());
        match trimmed.next() {
            None | Some('-' | '_') => {}
            Some(ch) if ch.is_whitespace() && trimmed.all(char::is_whitespace) => {}
            _ => return Self::Unsupported,
        }
        match (first, second) {
            (Some('e'), Some('n')) => Self::English,
            (Some('r'), Some('u')) => Self::Russian,
            _ => Self::Unsupported,
        }
    }

    /// The stored choice wins; otherwise respect the host's preference order.
    pub fn preferred(saved: Self, candidates: impl IntoIterator<Item = Self>) -> Self {
        match saved {
            Self::English | Self::Russian => saved,
            Self::Unsupported => candidates
                .into_iter()
                .find(|value| *value != Self::Unsupported)
                .unwrap_or(Self::English),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::AppLocale;

    #[test]
    fn stored_locale_codes_distinguish_unsupported_preferences() {
        for (stored, expected) in [("en", "en"), ("ru", "ru"), ("en-US", "unsupported")] {
            assert_eq!(<&str>::from(AppLocale::parse_app_locale(stored)), expected);
        }
    }
}
