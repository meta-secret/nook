//! Segment vocabulary for non-authorizing authentication-navigation evidence.
#[derive(Clone, Copy, strum::EnumString)]
#[strum(ascii_case_insensitive)]
enum AuthenticationPathSubject {
    #[strum(
        serialize = "login",
        serialize = "signin",
        serialize = "sign-in",
        serialize = "log-in"
    )]
    Login,
    #[strum(serialize = "signup", serialize = "sign-up", serialize = "register")]
    Registration,
    #[strum(serialize = "password", serialize = "passwd")]
    Password,
    #[strum(serialize = "auth")]
    Authentication,
    #[strum(serialize = "sso")]
    SingleSignOn,
    #[strum(serialize = "otp")]
    OneTimeCode,
    #[strum(serialize = "2fa")]
    TwoFactor,
    #[strum(serialize = "mfa")]
    MultiFactor,
    #[strum(serialize = "verify")]
    Verification,
}

pub struct AuthenticationNavigationPath<'a> {
    pathname: &'a str,
}
impl<'a> From<&'a str> for AuthenticationNavigationPath<'a> {
    fn from(pathname: &'a str) -> Self {
        Self { pathname }
    }
}
impl AuthenticationNavigationPath<'_> {
    #[must_use]
    pub fn has_authentication_segment(self) -> bool {
        self.pathname
            .split('/')
            .any(|segment| segment.parse::<AuthenticationPathSubject>().is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NavigationPathCase<'a> {
        pathname: &'a str,
        expected: bool,
    }
    impl NavigationPathCase<'_> {
        fn assert_recognition(self) {
            assert_eq!(
                AuthenticationNavigationPath::from(self.pathname).has_authentication_segment(),
                self.expected
            );
        }
    }
    #[test]
    fn authentication_paths_require_complete_segments() {
        for (pathname, expected) in [
            ("/login", true),
            ("/a/SIGN-IN/b", true),
            ("/password/", true),
            ("/notlogin", false),
            ("/login-more", false),
            ("/profile?login", false),
            ("/authenticator", false),
            ("/sso/verify", true),
        ] {
            NavigationPathCase { pathname, expected }.assert_recognition();
        }
    }
}

mod projection;
pub use projection::{
    AuthenticationNavigationPathObservation, AuthenticationNavigationPathProjection,
    AuthenticationNavigationPathRequest, AuthenticationOutcomePathname,
    AuthenticationOutcomePathnameError,
};
