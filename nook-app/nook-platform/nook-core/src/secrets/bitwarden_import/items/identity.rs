//! Bitwarden identity items (type 4) as person, address, and document records.
//!
//! One identity may produce a person, a postal address, a passport, a
//! driver's license, and a US Social Security number. Bitwarden's single
//! phone is the person's mobile phone. Company, username, and title have no
//! Nook field.

use super::BitwardenItemsWire;
use crate::secrets::import_support::ImportItemDisposition;
use crate::secrets::import_support::personal::{PersonalImportItem, PersonalImportPart};
use crate::secrets::personal_data::PresentParts;
use crate::{AddressFields, IdentityDocumentFields, IdentityDocumentKind, PersonFields};
use serde::Deserialize;
use zeroize::Zeroizing;

/// Foreign Bitwarden identity declaration: present, or absent/null.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum BitwardenIdentityPayload {
    Identity(Box<BitwardenIdentity>),
    Undeclared(()),
}

impl Default for BitwardenIdentityPayload {
    fn default() -> Self {
        Self::Undeclared(())
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct BitwardenIdentity {
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    first_name: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    middle_name: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    last_name: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    address1: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    address2: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    address3: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    city: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    state: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    postal_code: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    country: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    email: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    phone: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    passport_number: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    license_number: Zeroizing<String>,
    #[serde(default, deserialize_with = "BitwardenItemsWire::nullable_text")]
    ssn: Zeroizing<String>,
}

impl BitwardenIdentity {
    pub(super) fn disposition(&self, name: &str) -> ImportItemDisposition {
        let address_line2 = PresentParts {
            parts: &[&self.address2, &self.address3],
            separator: ", ",
        }
        .joined();
        // Bitwarden exports no printed name for its documents.
        let document = |kind, number: &str| {
            PersonalImportPart::document(IdentityDocumentFields {
                kind,
                number,
                issuer: "",
                issuing_country: "",
                issue_date: "",
                expiry_date: "",
                name_as_printed: "",
            })
        };
        PersonalImportItem {
            parts: vec![
                PersonalImportPart::person(PersonFields {
                    given_name: &self.first_name,
                    middle_name: &self.middle_name,
                    family_name: &self.last_name,
                    birth_date: "",
                    email: &self.email,
                    mobile_phone: &self.phone,
                    home_phone: "",
                    work_phone: "",
                }),
                PersonalImportPart::address(AddressFields {
                    label: name,
                    address_line1: &self.address1,
                    address_line2: &address_line2,
                    city: &self.city,
                    region: &self.state,
                    postal_code: &self.postal_code,
                    country: &self.country,
                }),
                document(IdentityDocumentKind::Passport, &self.passport_number),
                document(IdentityDocumentKind::DriversLicense, &self.license_number),
                PersonalImportPart::identity_ssn_field(&self.ssn),
            ],
        }
        .disposition()
    }
}

#[cfg(test)]
mod tests {
    use super::super::BitwardenItems;
    use crate::{IdentityDocumentKind, SecretValue};

    const IDENTITY: &str = r#"{"items":[{"id":"bw-identity","type":4,"name":"Personal","notes":null,
      "identity":{"title":"Ms","firstName":"Ada","middleName":null,"lastName":"Lovelace",
        "address1":"12 Analytical Row","address2":"Flat 3","address3":null,"city":"London",
        "state":"Greater London","postalCode":"W1 1AA","country":"GB","company":"Engines Ltd",
        "email":"ada@example.com","phone":"+44 20 7946 0958","ssn":"123-45-6789",
        "username":"ada","passportNumber":"X1234567","licenseNumber":"LOVEL812105AA9IJ"}}]}"#;

    #[test]
    fn identity_produces_person_address_passport_license_and_ssn() -> anyhow::Result<()> {
        let plan = BitwardenItems::try_from(IDENTITY)?.plan();
        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        let [
            SecretValue::Person(person),
            SecretValue::Address(address),
            SecretValue::IdentityDocument(passport),
            SecretValue::IdentityDocument(license),
            SecretValue::IdentityDocument(ssn),
        ] = plan.items.as_slice()
        else {
            anyhow::bail!("expected person, address, passport, license and SSN");
        };
        assert_eq!(person.mobile_phone, "+44 20 7946 0958");
        assert!(person.home_phone.is_empty());
        assert_eq!(ssn.kind, IdentityDocumentKind::SocialSecurity);
        assert_eq!(ssn.number, "123456789");
        assert_eq!(person.full_name(), "Ada Lovelace");
        assert_eq!(person.email, "ada@example.com");
        assert_eq!(address.label, "Personal");
        assert_eq!(address.address_line2, "Flat 3");
        assert_eq!(address.region, "Greater London");
        assert_eq!(passport.kind, IdentityDocumentKind::Passport);
        assert_eq!(passport.number, "X1234567");
        assert!(passport.name_as_printed.is_empty());
        assert_eq!(license.kind, IdentityDocumentKind::DriversLicense);
        Ok(())
    }

    #[test]
    fn non_us_ssn_values_are_left_out_without_skipping_the_identity() -> anyhow::Result<()> {
        let json = r#"{"items":[{"type":4,"name":"Taxpayer","identity":{"firstName":"Ada",
          "lastName":"Lovelace","address1":"1 Main St","city":"Springfield","country":"US",
          "ssn":"912-70-1234"}}]}"#;
        let plan = BitwardenItems::try_from(json)?.plan();
        assert_eq!(plan.source_count, 1.into());
        assert_eq!(plan.skipped_unsupported, 0.into());
        assert!(matches!(
            plan.items.as_slice(),
            [SecretValue::Person(_), SecretValue::Address(_)]
        ));
        Ok(())
    }

    #[test]
    fn sparse_identity_produces_only_present_records() -> anyhow::Result<()> {
        let json = r#"{"items":[{"type":4,"name":"Mail","identity":{"firstName":null,
          "lastName":null,"address1":"1 Main St","city":"Springfield","country":"US"}}]}"#;
        let plan = BitwardenItems::try_from(json)?.plan();
        let [SecretValue::Address(address)] = plan.items.as_slice() else {
            anyhow::bail!("expected one address");
        };
        assert_eq!(address.city, "Springfield");
        Ok(())
    }

    #[test]
    fn invalid_or_empty_identities_are_counted_as_skipped() -> anyhow::Result<()> {
        let json = r#"{"items":[
          {"type":4,"name":"Bad email","identity":{"firstName":"Ada","email":"not-an-email"}},
          {"type":4,"name":"Unissued SSN","identity":{"ssn":"000-00-0000"}},
          {"type":4,"name":"No payload","identity":null},
          {"id":"bitwarden-identity-1","type":4,"name":"Skipped identity"},
          {"type":2,"name":"Note","notes":"kept"}]}"#;
        let plan = BitwardenItems::try_from(json)?.plan();
        assert_eq!(plan.source_count, 5.into());
        assert_eq!(plan.skipped_unsupported, 4.into());
        assert!(matches!(
            plan.items.as_slice(),
            [SecretValue::SecureNote(_)]
        ));
        Ok(())
    }
}
