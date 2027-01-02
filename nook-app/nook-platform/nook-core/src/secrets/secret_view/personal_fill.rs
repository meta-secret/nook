//! Minimum plaintext projection for an explicit personal-data form fill.
//!
//! The extension classifies page fields into [`PersonalFieldKind`]s and asks
//! for one user-selected record. Only the requested kinds of that record's
//! group leave this owner, each in a zeroizing buffer. Personal data is not
//! site-bound, so no origin admission applies.

use crate::{
    AddressSecret, CalendarDate, CalendarDateError, CreditCardSecret, PersonSecret, SecretRecord,
    SecretType, SecretValue,
};
use std::fmt;
use zeroize::{Zeroize, Zeroizing};

pub use nook_companion_core::{PersonalFieldGroup, PersonalFieldKind};

/// The one secret type whose records fill a personal field group.
///
/// Record listing for a fill offer and the fill projection both use this
/// mapping, so the offered records are exactly the records the reveal admits.
pub trait PersonalFillRecordType {
    fn record_type(self) -> SecretType;
}

impl PersonalFillRecordType for PersonalFieldGroup {
    fn record_type(self) -> SecretType {
        match self {
            PersonalFieldGroup::Person => SecretType::Person,
            PersonalFieldGroup::Address => SecretType::Address,
            PersonalFieldGroup::Card => SecretType::CreditCard,
        }
    }
}

/// One derived value for one requested field kind.
pub struct PersonalFillValue {
    kind: PersonalFieldKind,
    value: Zeroizing<String>,
}

impl PersonalFillValue {
    #[must_use]
    pub fn kind(&self) -> PersonalFieldKind {
        self.kind
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.value.as_str()
    }
}

impl Zeroize for PersonalFillValue {
    fn zeroize(&mut self) {
        self.value.zeroize();
    }
}

impl fmt::Debug for PersonalFillValue {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PersonalFillValue")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

/// Values for the requested kinds, in request order, without empty values.
#[derive(Debug, Default)]
pub struct PersonalFillValues {
    values: Vec<PersonalFillValue>,
}

impl PersonalFillValues {
    #[must_use]
    pub fn values(&self) -> &[PersonalFillValue] {
        &self.values
    }

    #[must_use]
    fn with_value(mut self, value: PersonalFillValue) -> Self {
        if let 1.. = value.value.len() {
            self.values.push(value);
        }
        self
    }
}

impl Zeroize for PersonalFillValues {
    fn zeroize(&mut self) {
        self.values.iter_mut().for_each(Zeroize::zeroize);
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PersonalFillError {
    #[error("selected secret type {secret_type} cannot fill {group:?} fields")]
    GroupMismatch {
        secret_type: SecretType,
        group: PersonalFieldGroup,
    },
    #[error("requested field {kind:?} does not belong to {group:?} fields")]
    KindOutsideGroup {
        kind: PersonalFieldKind,
        group: PersonalFieldGroup,
    },
    #[error("stored birth date is not a calendar date")]
    StoredBirthDateInvalid(#[from] CalendarDateError),
}

/// One explicit, user-initiated fill of a decrypted personal-data record.
pub struct PersonalFillProjection<'a> {
    pub record: SecretRecord,
    pub group: PersonalFieldGroup,
    pub kinds: &'a [PersonalFieldKind],
}

impl Drop for PersonalFillProjection<'_> {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl Zeroize for PersonalFillProjection<'_> {
    fn zeroize(&mut self) {
        self.record.zeroize_plaintext();
    }
}

impl fmt::Debug for PersonalFillProjection<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PersonalFillProjection")
            .field("secret_type", &SecretType::from(&self.record.data))
            .field("group", &self.group)
            .field("kinds", &self.kinds)
            .finish_non_exhaustive()
    }
}

/// The record payload admitted for the requested group.
enum GroupRecord<'a> {
    Person(&'a PersonSecret),
    Address(&'a AddressSecret),
    Card(&'a CreditCardSecret),
}

impl PersonalFillProjection<'_> {
    /// Bind every requested kind before copying any plaintext out of the record.
    pub fn reveal(self) -> Result<PersonalFillValues, PersonalFillError> {
        SelectedFields::try_from(&self)?.reveal()
    }
}

impl<'a> TryFrom<&'a PersonalFillProjection<'_>> for GroupRecord<'a> {
    type Error = PersonalFillError;

    fn try_from(request: &'a PersonalFillProjection<'_>) -> Result<Self, Self::Error> {
        match (request.group, &request.record.data) {
            (PersonalFieldGroup::Person, SecretValue::Person(person)) => Ok(Self::Person(person)),
            (PersonalFieldGroup::Address, SecretValue::Address(address)) => {
                Ok(Self::Address(address))
            }
            (PersonalFieldGroup::Card, SecretValue::CreditCard(card)) => Ok(Self::Card(card)),
            (group, other) => Err(PersonalFillError::GroupMismatch {
                secret_type: SecretType::from(other),
                group,
            }),
        }
    }
}

/// A request can only select these projections. No branch can read an entire record.
enum SelectedSource<'a> {
    Stored(&'a str),
    FullName(&'a PersonSecret),
    PreferredPhone(&'a PersonSecret),
    Birth { stored: &'a str, part: BirthPart },
    Street(&'a AddressSecret),
    Expiration(&'a CreditCardSecret),
}

enum BirthPart {
    Date,
    Day,
    Month,
    Year,
}

struct SelectedField<'a> {
    kind: PersonalFieldKind,
    source: SelectedSource<'a>,
}

struct SelectedFields<'a>(Vec<SelectedField<'a>>);

impl<'a> TryFrom<&'a PersonalFillProjection<'_>> for SelectedFields<'a> {
    type Error = PersonalFillError;

    fn try_from(request: &'a PersonalFillProjection<'_>) -> Result<Self, Self::Error> {
        let record = GroupRecord::try_from(request)?;
        let mut fields = Vec::<SelectedField<'a>>::with_capacity(request.kinds.len());
        for &kind in request.kinds {
            let None = fields.iter().find(|item| item.kind == kind) else {
                continue;
            };
            fields.push(record.select(kind)?);
        }
        Ok(Self(fields))
    }
}

impl<'a> GroupRecord<'a> {
    fn select(&self, kind: PersonalFieldKind) -> Result<SelectedField<'a>, PersonalFillError> {
        use PersonalFieldKind as Kind;
        use SelectedSource as Source;
        let source = match (self, kind) {
            (Self::Person(p), Kind::GivenName) => Source::Stored(&p.given_name),
            (Self::Person(p), Kind::AdditionalName) => Source::Stored(&p.middle_name),
            (Self::Person(p), Kind::FamilyName) => Source::Stored(&p.family_name),
            (Self::Person(p), Kind::FullName) => Source::FullName(p),
            (Self::Person(p), Kind::Email) => Source::Stored(&p.email),
            (Self::Person(p), Kind::Phone) => Source::PreferredPhone(p),
            (Self::Person(p), Kind::BirthDate) => Source::Birth {
                stored: &p.birth_date,
                part: BirthPart::Date,
            },
            (Self::Person(p), Kind::BirthDay) => Source::Birth {
                stored: &p.birth_date,
                part: BirthPart::Day,
            },
            (Self::Person(p), Kind::BirthMonth) => Source::Birth {
                stored: &p.birth_date,
                part: BirthPart::Month,
            },
            (Self::Person(p), Kind::BirthYear) => Source::Birth {
                stored: &p.birth_date,
                part: BirthPart::Year,
            },
            (Self::Address(a), Kind::StreetAddress) => Source::Street(a),
            (Self::Address(a), Kind::AddressLine1) => Source::Stored(&a.address_line1),
            (Self::Address(a), Kind::AddressLine2) => Source::Stored(&a.address_line2),
            (Self::Address(a), Kind::AddressLevel1) => Source::Stored(&a.region),
            (Self::Address(a), Kind::AddressLevel2) => Source::Stored(&a.city),
            (Self::Address(a), Kind::PostalCode) => Source::Stored(&a.postal_code),
            (Self::Address(a), Kind::CountryCode | Kind::CountryName) => Source::Stored(&a.country),
            (Self::Card(c), Kind::CardholderName) => Source::Stored(&c.cardholder_name),
            (Self::Card(c), Kind::CardNumber) => Source::Stored(&c.number),
            (Self::Card(c), Kind::CardExpiration) => Source::Expiration(c),
            (Self::Card(c), Kind::CardExpirationMonth) => Source::Stored(&c.expiration_month),
            (Self::Card(c), Kind::CardExpirationYear) => Source::Stored(&c.expiration_year),
            (Self::Card(c), Kind::CardSecurityCode) => Source::Stored(&c.cvv),
            (record, kind) => {
                let group = match record {
                    Self::Person(_) => PersonalFieldGroup::Person,
                    Self::Address(_) => PersonalFieldGroup::Address,
                    Self::Card(_) => PersonalFieldGroup::Card,
                };
                return Err(PersonalFillError::KindOutsideGroup { kind, group });
            }
        };
        Ok(SelectedField { kind, source })
    }
}

impl SelectedFields<'_> {
    fn reveal(self) -> Result<PersonalFillValues, PersonalFillError> {
        let Self(fields) = self;
        fields
            .into_iter()
            .try_fold(PersonalFillValues::default(), |values, field| {
                Ok(values.with_value(PersonalFillValue::try_from(field)?))
            })
    }
}

impl TryFrom<SelectedField<'_>> for PersonalFillValue {
    type Error = PersonalFillError;

    fn try_from(field: SelectedField<'_>) -> Result<Self, Self::Error> {
        use SelectedSource as Source;
        let value = Zeroizing::new(match field.source {
            Source::Stored(text) => text.to_owned(),
            Source::FullName(person) => person.full_name(),
            Source::PreferredPhone(person) => person.preferred_phone().to_owned(),
            Source::Birth { stored: "", .. } => String::new(),
            Source::Birth { stored, part } => {
                let date = CalendarDate::try_from(stored)?;
                match part {
                    BirthPart::Date => date.iso_text(),
                    BirthPart::Day => date.day_text(),
                    BirthPart::Month => date.month_text(),
                    BirthPart::Year => date.year_text(),
                }
            }
            Source::Street(address) => match address.address_line2.as_str() {
                "" => address.address_line1.clone(),
                line2 => format!("{}\n{line2}", address.address_line1),
            },
            Source::Expiration(card) => match (
                card.expiration_month.as_str(),
                card.expiration_year.as_str(),
            ) {
                ("", _) | (_, "") => String::new(),
                (month, year) => {
                    let short_year = Zeroizing::new(year.chars().skip(2).collect::<String>());
                    format!("{month}/{}", short_year.as_str())
                }
            },
        });
        Ok(Self {
            kind: field.kind,
            value,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{
        PersonalFieldGroup, PersonalFieldKind, PersonalFillError, PersonalFillProjection,
        PersonalFillRecordType, PersonalFillValues,
    };
    use crate::{
        AddressFields, AddressSecret, CreditCardFields, CreditCardSecret, IdentityDocumentFields,
        IdentityDocumentKind, IdentityDocumentSecret, LoginSecret, PersonFields, PersonSecret,
        SecretRecord, SecretType, SecretValue, ValidationError,
    };
    use zeroize::Zeroize;

    fn person() -> anyhow::Result<SecretRecord> {
        Ok(SecretRecord::from(SecretValue::Person(
            PersonSecret::try_from(PersonFields {
                given_name: "Ada",
                middle_name: "Augusta",
                family_name: "Lovelace",
                birth_date: "1815-03-07",
                email: "ada@example.com",
                mobile_phone: "+44 20 7946 0958",
                home_phone: "",
                work_phone: "",
            })?,
        )))
    }

    fn address(address_line2: &str) -> anyhow::Result<SecretRecord> {
        Ok(SecretRecord::from(SecretValue::Address(
            AddressSecret::try_from(AddressFields {
                label: "Home",
                address_line1: "12 Analytical Row",
                address_line2,
                city: "London",
                region: "Greater London",
                postal_code: "W1 1AA",
                country: "GB",
            })?,
        )))
    }

    struct CardExpiry<'a> {
        month: &'a str,
        year: &'a str,
    }

    impl TryFrom<&CardExpiry<'_>> for SecretRecord {
        type Error = ValidationError;

        fn try_from(expiry: &CardExpiry<'_>) -> Result<Self, Self::Error> {
            let card = CreditCardSecret::try_from(CreditCardFields {
                title: "Personal Visa",
                cardholder_name: "ADA LOVELACE",
                number: "4111 1111 1111 1111",
                expiration_month: expiry.month,
                expiration_year: expiry.year,
                cvv: "123",
                notes: "never projected",
            })?;
            Ok(Self::from(SecretValue::CreditCard(card)))
        }
    }

    const UNDATED: CardExpiry<'static> = CardExpiry {
        month: "",
        year: "",
    };

    struct Reveal<'a> {
        record: SecretRecord,
        group: PersonalFieldGroup,
        kinds: &'a [PersonalFieldKind],
    }

    struct FilledValue {
        kind: PersonalFieldKind,
        value: String,
    }

    impl Reveal<'_> {
        fn values(self) -> Result<PersonalFillValues, PersonalFillError> {
            PersonalFillProjection {
                record: self.record,
                group: self.group,
                kinds: self.kinds,
            }
            .reveal()
        }

        fn filled(self) -> anyhow::Result<Vec<FilledValue>> {
            Ok(self
                .values()?
                .values()
                .iter()
                .map(|value| FilledValue {
                    kind: value.kind(),
                    value: value.as_str().to_owned(),
                })
                .collect())
        }
    }

    fn assert_filled(actual: &[FilledValue], expected: &[(PersonalFieldKind, &str)]) {
        assert_eq!(actual.len(), expected.len());
        for (filled, (kind, value)) in actual.iter().zip(expected) {
            assert_eq!(filled.kind, *kind);
            assert_eq!(filled.value, *value);
        }
    }

    #[test]
    fn person_kinds_derive_names_and_birth_date_parts() -> anyhow::Result<()> {
        use PersonalFieldKind::{
            AdditionalName, BirthDate, BirthDay, BirthMonth, BirthYear, Email, FamilyName,
            FullName, GivenName, Phone,
        };
        let filled = Reveal {
            record: person()?,
            group: PersonalFieldGroup::Person,
            kinds: &[
                GivenName,
                AdditionalName,
                FamilyName,
                FullName,
                BirthDate,
                BirthDay,
                BirthMonth,
                BirthYear,
                Email,
                Phone,
            ],
        }
        .filled()?;
        assert_filled(
            &filled,
            &[
                (GivenName, "Ada"),
                (AdditionalName, "Augusta"),
                (FamilyName, "Lovelace"),
                (FullName, "Ada Augusta Lovelace"),
                (BirthDate, "1815-03-07"),
                (BirthDay, "07"),
                (BirthMonth, "03"),
                (BirthYear, "1815"),
                (Email, "ada@example.com"),
                (Phone, "+44 20 7946 0958"),
            ],
        );
        Ok(())
    }

    #[test]
    fn phone_fills_mobile_then_home_then_work() -> anyhow::Result<()> {
        for (mobile_phone, home_phone, work_phone, expected) in [
            ("+1 555 0100", "+1 555 0101", "+1 555 0102", "+1 555 0100"),
            ("", "+1 555 0101", "+1 555 0102", "+1 555 0101"),
            ("", "", "+1 555 0102", "+1 555 0102"),
        ] {
            let mut record = person()?;
            if let SecretValue::Person(person) = &mut record.data {
                person.mobile_phone = mobile_phone.to_owned();
                person.home_phone = home_phone.to_owned();
                person.work_phone = work_phone.to_owned();
            }
            let filled = Reveal {
                record,
                group: PersonalFieldGroup::Person,
                kinds: &[PersonalFieldKind::Phone],
            }
            .filled()?;
            assert_filled(&filled, &[(PersonalFieldKind::Phone, expected)]);
        }
        Ok(())
    }

    #[test]
    fn address_kinds_join_street_lines_and_map_levels_and_country() -> anyhow::Result<()> {
        use PersonalFieldKind::{
            AddressLevel1, AddressLevel2, AddressLine1, AddressLine2, CountryCode, CountryName,
            PostalCode, StreetAddress,
        };
        let filled = Reveal {
            record: address("Flat 3")?,
            group: PersonalFieldGroup::Address,
            kinds: &[
                StreetAddress,
                AddressLine1,
                AddressLine2,
                AddressLevel1,
                AddressLevel2,
                PostalCode,
                CountryCode,
                CountryName,
            ],
        }
        .filled()?;
        assert_filled(
            &filled,
            &[
                (StreetAddress, "12 Analytical Row\nFlat 3"),
                (AddressLine1, "12 Analytical Row"),
                (AddressLine2, "Flat 3"),
                (AddressLevel1, "Greater London"),
                (AddressLevel2, "London"),
                (PostalCode, "W1 1AA"),
                (CountryCode, "GB"),
                (CountryName, "GB"),
            ],
        );
        let single_line = Reveal {
            record: address("")?,
            group: PersonalFieldGroup::Address,
            kinds: &[StreetAddress, AddressLine2],
        }
        .filled()?;
        assert_filled(&single_line, &[(StreetAddress, "12 Analytical Row")]);
        Ok(())
    }

    #[test]
    fn card_kinds_format_expiry_and_include_security_code() -> anyhow::Result<()> {
        use PersonalFieldKind::{
            CardExpiration, CardExpirationMonth, CardExpirationYear, CardNumber, CardSecurityCode,
            CardholderName,
        };
        let kinds = [
            CardholderName,
            CardNumber,
            CardExpiration,
            CardExpirationMonth,
            CardExpirationYear,
            CardSecurityCode,
        ];
        let filled = Reveal {
            record: SecretRecord::try_from(&CardExpiry {
                month: "7",
                year: "2031",
            })?,
            group: PersonalFieldGroup::Card,
            kinds: &kinds,
        }
        .filled()?;
        assert_filled(
            &filled,
            &[
                (CardholderName, "ADA LOVELACE"),
                (CardNumber, "4111111111111111"),
                (CardExpiration, "07/31"),
                (CardExpirationMonth, "07"),
                (CardExpirationYear, "2031"),
                (CardSecurityCode, "123"),
            ],
        );
        let undated = Reveal {
            record: SecretRecord::try_from(&UNDATED)?,
            group: PersonalFieldGroup::Card,
            kinds: &kinds,
        }
        .filled()?;
        assert_filled(
            &undated,
            &[
                (CardholderName, "ADA LOVELACE"),
                (CardNumber, "4111111111111111"),
                (CardSecurityCode, "123"),
            ],
        );
        Ok(())
    }

    #[test]
    fn empty_values_are_omitted_and_duplicate_kinds_fill_once() -> anyhow::Result<()> {
        let record =
            SecretRecord::from(SecretValue::Person(PersonSecret::try_from(PersonFields {
                given_name: "Ada",
                middle_name: "",
                family_name: "",
                birth_date: "",
                email: "",
                mobile_phone: "",
                home_phone: "",
                work_phone: "",
            })?));
        let filled = Reveal {
            record,
            group: PersonalFieldGroup::Person,
            kinds: &[
                PersonalFieldKind::GivenName,
                PersonalFieldKind::FamilyName,
                PersonalFieldKind::BirthYear,
                PersonalFieldKind::Email,
                PersonalFieldKind::GivenName,
            ],
        }
        .filled()?;
        assert_filled(&filled, &[(PersonalFieldKind::GivenName, "Ada")]);
        Ok(())
    }

    #[test]
    fn rejects_records_outside_the_requested_group() -> anyhow::Result<()> {
        let document = SecretRecord::from(SecretValue::IdentityDocument(
            IdentityDocumentSecret::try_from(IdentityDocumentFields {
                kind: IdentityDocumentKind::Passport,
                issuer: "",
                number: "X1234567",
                issuing_country: "GB",
                issue_date: "",
                expiry_date: "",
                name_as_printed: "ADA LOVELACE",
            })?,
        ));
        let login = SecretRecord::from(SecretValue::Login(LoginSecret {
            website_url: "https://example.com".to_owned(),
            username: "ada".to_owned(),
            password: "pw".to_owned(),
            notes: String::new(),
        }));
        for (record, group, secret_type) in [
            (person()?, PersonalFieldGroup::Address, SecretType::Person),
            (address("")?, PersonalFieldGroup::Card, SecretType::Address),
            (
                SecretRecord::try_from(&UNDATED)?,
                PersonalFieldGroup::Person,
                SecretType::CreditCard,
            ),
            (
                document,
                PersonalFieldGroup::Person,
                SecretType::IdentityDocument,
            ),
            (login, PersonalFieldGroup::Card, SecretType::Login),
        ] {
            assert_eq!(
                Reveal {
                    record,
                    group,
                    kinds: &[],
                }
                .values()
                .map(|values| values.values().len()),
                Err(PersonalFillError::GroupMismatch { secret_type, group })
            );
        }
        Ok(())
    }

    #[test]
    fn listing_filter_type_is_exactly_the_type_the_projection_admits() -> anyhow::Result<()> {
        for group in [
            PersonalFieldGroup::Person,
            PersonalFieldGroup::Address,
            PersonalFieldGroup::Card,
        ] {
            let filter = crate::SecretTypeFilter::Only(group.record_type());
            for record in [person()?, address("")?, SecretRecord::try_from(&UNDATED)?] {
                let listed = filter.matches(SecretType::from(&record.data));
                let admitted = Reveal {
                    record,
                    group,
                    kinds: &[],
                }
                .values()
                .is_ok();
                assert_eq!(listed, admitted, "{group:?}");
            }
        }
        Ok(())
    }

    #[test]
    fn rejects_kinds_outside_the_requested_group() -> anyhow::Result<()> {
        assert_eq!(
            Reveal {
                record: person()?,
                group: PersonalFieldGroup::Person,
                kinds: &[PersonalFieldKind::GivenName, PersonalFieldKind::CardNumber],
            }
            .values()
            .map(|values| values.values().len()),
            Err(PersonalFillError::KindOutsideGroup {
                kind: PersonalFieldKind::CardNumber,
                group: PersonalFieldGroup::Person,
            })
        );
        Ok(())
    }

    #[test]
    fn invalid_stored_birth_date_fails_closed() -> anyhow::Result<()> {
        let mut record = person()?;
        if let SecretValue::Person(person) = &mut record.data {
            person.birth_date = "1815-02-30".to_owned();
        }
        assert_eq!(
            Reveal {
                record,
                group: PersonalFieldGroup::Person,
                kinds: &[PersonalFieldKind::BirthDay],
            }
            .values()
            .map(|values| values.values().len()),
            Err(PersonalFillError::StoredBirthDateInvalid(
                crate::CalendarDateError
            ))
        );
        Ok(())
    }

    #[test]
    fn values_redact_debug_and_zeroize() -> anyhow::Result<()> {
        let mut values = Reveal {
            record: SecretRecord::try_from(&CardExpiry {
                month: "12",
                year: "2030",
            })?,
            group: PersonalFieldGroup::Card,
            kinds: &[
                PersonalFieldKind::CardNumber,
                PersonalFieldKind::CardSecurityCode,
            ],
        }
        .values()?;
        let debug = format!("{values:?}");
        assert!(debug.contains("CardNumber"));
        assert!(!debug.contains("4111"));
        assert!(!debug.contains("123"));
        values.zeroize();
        assert!(
            values
                .values()
                .iter()
                .all(|value| value.as_str().is_empty())
        );

        let projection = PersonalFillProjection {
            record: person()?,
            group: PersonalFieldGroup::Person,
            kinds: &[PersonalFieldKind::Email],
        };
        let debug = format!("{projection:?}");
        assert!(debug.contains("Person"));
        assert!(!debug.contains("ada@example.com"));
        Ok(())
    }
}
