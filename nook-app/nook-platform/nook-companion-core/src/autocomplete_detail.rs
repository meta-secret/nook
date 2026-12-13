//! Recognized HTML autocomplete tokens shared by personal and login field classifiers.
//! Unknown browser values and the open section-* prefix are handled by each caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, strum::EnumString)]
#[strum(serialize_all = "kebab-case", ascii_case_insensitive)]
pub enum AutocompleteDetail {
    On,
    Off,
    Shipping,
    Billing,
    Home,
    Work,
    Mobile,
    Fax,
    Pager,
    Webauthn,
    GivenName,
    AdditionalName,
    FamilyName,
    Name,
    Bday,
    BdayDay,
    BdayMonth,
    BdayYear,
    Email,
    Tel,
    TelNational,
    TelLocal,
    TelCountryCode,
    TelAreaCode,
    TelLocalPrefix,
    TelLocalSuffix,
    StreetAddress,
    #[strum(serialize = "address-line1")]
    AddressLine1,
    #[strum(serialize = "address-line2")]
    AddressLine2,
    #[strum(serialize = "address-level1")]
    AddressLevel1,
    #[strum(serialize = "address-level2")]
    AddressLevel2,
    PostalCode,
    Country,
    CountryName,
    CcName,
    CcGivenName,
    CcFamilyName,
    CcNumber,
    CcExp,
    CcExpMonth,
    CcExpYear,
    CcCsc,
    TelExtension,
    Impp,
    HonorificPrefix,
    HonorificSuffix,
    Nickname,
    Username,
    NewPassword,
    CurrentPassword,
    OneTimeCode,
    OrganizationTitle,
    Organization,
    #[strum(serialize = "address-line3")]
    AddressLine3,
    #[strum(serialize = "address-level3")]
    AddressLevel3,
    #[strum(serialize = "address-level4")]
    AddressLevel4,
    CcAdditionalName,
    CcType,
    TransactionCurrency,
    TransactionAmount,
    Language,
    Sex,
    Url,
    Photo,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authentication_tokens_match_whole_ascii_case_insensitive_values() {
        for (raw, expected) in [
            ("USERNAME", AutocompleteDetail::Username),
            ("New-Password", AutocompleteDetail::NewPassword),
            ("cc-csc", AutocompleteDetail::CcCsc),
            ("tel-national", AutocompleteDetail::TelNational),
            ("address-level1", AutocompleteDetail::AddressLevel1),
            ("webauthn", AutocompleteDetail::Webauthn),
        ] {
            assert_eq!(raw.parse(), Ok(expected));
        }
        assert!("username-extra".parse::<AutocompleteDetail>().is_err());
        assert!(" email".parse::<AutocompleteDetail>().is_err());
    }
}
