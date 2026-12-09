//! Public release chooser routes. Bookmarked and archived releases use the same paths.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseRoute {
    English,
    Russian,
}

impl ReleaseRoute {
    pub const ALL: [Self; 2] = [Self::English, Self::Russian];

    /// Stable suffix of the canonical public URL, relative to `/releases/`.
    #[must_use]
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::English => "",
            Self::Russian => "ru",
        }
    }

    /// Static entry document emitted in both current and historical archives.
    #[must_use]
    pub const fn file(self) -> &'static str {
        match self {
            Self::English => "index.html",
            Self::Russian => "ru.html",
        }
    }

    #[must_use]
    pub const fn relative_paths(self) -> &'static [&'static str] {
        match self {
            Self::English => &["/releases"],
            Self::Russian => &["/releases/ru", "/releases/ru.html"],
        }
    }

    #[must_use]
    pub fn from_relative_path(path: &str) -> Option<Self> {
        let path = path.strip_suffix('/').unwrap_or(path);
        Self::ALL
            .into_iter()
            .find(|route| route.relative_paths().contains(&path))
    }
}

#[cfg(test)]
mod tests {
    use super::ReleaseRoute;

    #[test]
    fn chooser_bookmarks_round_trip_and_versioned_archives_are_separate() {
        for route in ReleaseRoute::ALL {
            let canonical = format!("/releases/{}", route.suffix());
            assert_eq!(ReleaseRoute::from_relative_path(&canonical), Some(route));
        }
        assert_eq!(
            ReleaseRoute::from_relative_path("/releases/ru.html"),
            Some(ReleaseRoute::Russian)
        );
        assert_eq!(ReleaseRoute::from_relative_path("/releases/v3.0.1"), None);
        assert_eq!(ReleaseRoute::from_relative_path("/releases/rubbish"), None);
    }
}
