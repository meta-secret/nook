//! Native labels for language pickers, also used by the build-time web generator.
#[derive(Clone, Copy)]
pub(crate) struct LocaleOption {
    pub code: &'static str,
    pub autonym: &'static str,
}

impl LocaleOption {
    pub const ENGLISH: Self = Self {
        code: "en",
        autonym: "English",
    };
    pub const RUSSIAN: Self = Self {
        code: "ru",
        autonym: "Русский",
    };
}
