//! Typed form inputs for personal-data secrets.
//!
//! These structural DTOs cross the WASM boundary through `tsify` and are
//! validated only by the payload constructors in `secrets::personal_data`.

use crate::{
    AddressFields, DomesticAccountFields, IdentityDocumentFields, IdentityDocumentKind,
    InternationalAccountFields, PersonFields,
};
use serde::Deserialize;
use std::fmt;
use tsify::Tsify;

/// Unvalidated person form input.
#[derive(Clone, PartialEq, Eq, Deserialize, Tsify, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PersonSecretForm {
    pub given_name: String,
    pub middle_name: String,
    pub family_name: String,
    pub birth_date: String,
    pub email: String,
    pub mobile_phone: String,
    pub home_phone: String,
    pub work_phone: String,
}

/// Unvalidated postal-address form input.
#[derive(Clone, PartialEq, Eq, Deserialize, Tsify, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddressSecretForm {
    pub label: String,
    pub address_line1: String,
    pub address_line2: String,
    pub city: String,
    pub region: String,
    pub postal_code: String,
    pub country: String,
}

/// Unvalidated identity-document form input.
#[derive(Clone, PartialEq, Eq, Deserialize, Tsify, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IdentityDocumentSecretForm {
    #[zeroize(skip)]
    pub kind: IdentityDocumentKind,
    pub number: String,
    pub issuer: String,
    pub issuing_country: String,
    pub issue_date: String,
    pub expiry_date: String,
    pub name_as_printed: String,
}

/// Unvalidated international-account (IBAN) form input.
#[derive(Clone, PartialEq, Eq, Deserialize, Tsify, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InternationalAccountSecretForm {
    pub account_holder: String,
    pub bank_name: String,
    pub iban: String,
    pub swift_bic: String,
}

/// Unvalidated US domestic-account form input.
#[derive(Clone, PartialEq, Eq, Deserialize, Tsify, zeroize::ZeroizeOnDrop)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DomesticAccountSecretForm {
    pub account_holder: String,
    pub bank_name: String,
    pub account_number: String,
    pub routing_number: String,
}

impl fmt::Debug for PersonSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PersonSecretForm")
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for AddressSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AddressSecretForm")
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for IdentityDocumentSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("IdentityDocumentSecretForm")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for InternationalAccountSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InternationalAccountSecretForm")
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for DomesticAccountSecretForm {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DomesticAccountSecretForm")
            .finish_non_exhaustive()
    }
}

impl<'a> From<&'a PersonSecretForm> for PersonFields<'a> {
    fn from(form: &'a PersonSecretForm) -> Self {
        Self {
            given_name: &form.given_name,
            middle_name: &form.middle_name,
            family_name: &form.family_name,
            birth_date: &form.birth_date,
            email: &form.email,
            mobile_phone: &form.mobile_phone,
            home_phone: &form.home_phone,
            work_phone: &form.work_phone,
        }
    }
}

impl<'a> From<&'a AddressSecretForm> for AddressFields<'a> {
    fn from(form: &'a AddressSecretForm) -> Self {
        Self {
            label: &form.label,
            address_line1: &form.address_line1,
            address_line2: &form.address_line2,
            city: &form.city,
            region: &form.region,
            postal_code: &form.postal_code,
            country: &form.country,
        }
    }
}

impl<'a> From<&'a IdentityDocumentSecretForm> for IdentityDocumentFields<'a> {
    fn from(form: &'a IdentityDocumentSecretForm) -> Self {
        Self {
            kind: form.kind,
            number: &form.number,
            issuer: &form.issuer,
            issuing_country: &form.issuing_country,
            issue_date: &form.issue_date,
            expiry_date: &form.expiry_date,
            name_as_printed: &form.name_as_printed,
        }
    }
}

impl<'a> From<&'a InternationalAccountSecretForm> for InternationalAccountFields<'a> {
    fn from(form: &'a InternationalAccountSecretForm) -> Self {
        Self {
            account_holder: &form.account_holder,
            bank_name: &form.bank_name,
            iban: &form.iban,
            swift_bic: &form.swift_bic,
        }
    }
}

impl<'a> From<&'a DomesticAccountSecretForm> for DomesticAccountFields<'a> {
    fn from(form: &'a DomesticAccountSecretForm) -> Self {
        Self {
            account_holder: &form.account_holder,
            bank_name: &form.bank_name,
            account_number: &form.account_number,
            routing_number: &form.routing_number,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AddressSecretForm, DomesticAccountSecretForm, IdentityDocumentSecretForm,
        InternationalAccountSecretForm, PersonSecretForm,
    };
    use crate::errors::SecretPayloadError;
    use crate::{
        IdentityDocumentKind, SecretFormFields, SecretPayloadYaml, SecretType, SecretValue,
        ValidationError,
    };

    fn person_form() -> PersonSecretForm {
        PersonSecretForm {
            given_name: " Ada ".to_owned(),
            middle_name: String::new(),
            family_name: "Lovelace".to_owned(),
            birth_date: "1815-12-10".to_owned(),
            email: "ada@example.com".to_owned(),
            mobile_phone: "+44 20 7946 0958".to_owned(),
            home_phone: String::new(),
            work_phone: "+44 20 7946 0000".to_owned(),
        }
    }

    fn address_form() -> AddressSecretForm {
        AddressSecretForm {
            label: "Home".to_owned(),
            address_line1: "12 Analytical Row".to_owned(),
            address_line2: "Flat 3".to_owned(),
            city: "London".to_owned(),
            region: "Greater London".to_owned(),
            postal_code: "W1 1AA".to_owned(),
            country: "United Kingdom".to_owned(),
        }
    }

    fn document_form() -> IdentityDocumentSecretForm {
        IdentityDocumentSecretForm {
            kind: IdentityDocumentKind::NationalId,
            number: "ID-998877".to_owned(),
            issuer: "HM Passport Office".to_owned(),
            issuing_country: "GB".to_owned(),
            issue_date: "2021-03-01".to_owned(),
            expiry_date: "2031-03-01".to_owned(),
            name_as_printed: "ADA LOVELACE".to_owned(),
        }
    }

    fn international_form() -> InternationalAccountSecretForm {
        InternationalAccountSecretForm {
            account_holder: "Ada Lovelace".to_owned(),
            bank_name: "Analytical Bank".to_owned(),
            iban: "de89 3704 0044 0532 0130 00".to_owned(),
            swift_bic: "cobadeffxxx".to_owned(),
        }
    }

    fn domestic_form() -> DomesticAccountSecretForm {
        DomesticAccountSecretForm {
            account_holder: "Ada Lovelace".to_owned(),
            bank_name: "Federal Bank".to_owned(),
            account_number: "0001-2345-6789".to_owned(),
            routing_number: "011000015".to_owned(),
        }
    }

    fn round_trip(fields: &SecretFormFields) -> anyhow::Result<SecretValue> {
        let yaml = SecretPayloadYaml::try_from(fields)?;
        let value = SecretValue::from_yaml(SecretType::from(fields), &yaml)?;
        assert_eq!(SecretType::from(&value), SecretType::from(fields));
        assert_eq!(SecretPayloadYaml::try_from(&value)?.as_str(), yaml.as_str());
        Ok(value)
    }

    #[test]
    fn every_personal_form_round_trips_through_validated_camel_case_yaml() -> anyhow::Result<()> {
        let SecretValue::Person(person) = round_trip(&SecretFormFields::Person(person_form()))?
        else {
            anyhow::bail!("expected person");
        };
        assert_eq!(person.given_name, "Ada");

        let fields = SecretFormFields::Address(address_form());
        let yaml = SecretPayloadYaml::try_from(&fields)?;
        assert!(yaml.as_str().contains("addressLine1: 12 Analytical Row"));
        assert!(yaml.as_str().contains("postalCode: W1 1AA"));
        round_trip(&fields)?;

        let fields = SecretFormFields::IdentityDocument(document_form());
        let yaml = SecretPayloadYaml::try_from(&fields)?;
        assert!(yaml.as_str().contains("kind: national-id"));
        assert!(yaml.as_str().contains("nameAsPrinted: ADA LOVELACE"));
        round_trip(&fields)?;

        let fields = SecretFormFields::InternationalAccount(international_form());
        let yaml = SecretPayloadYaml::try_from(&fields)?;
        assert!(yaml.as_str().contains("iban: DE89370400440532013000"));
        assert!(yaml.as_str().contains("swiftBic: COBADEFFXXX"));
        let SecretValue::InternationalAccount(account) = round_trip(&fields)? else {
            anyhow::bail!("expected international account");
        };
        assert_eq!(account.iban, "DE89370400440532013000");

        let fields = SecretFormFields::DomesticAccount(domestic_form());
        let yaml = SecretPayloadYaml::try_from(&fields)?;
        assert!(yaml.as_str().contains("routingNumber: '011000015'"));
        let SecretValue::DomesticAccount(account) = round_trip(&fields)? else {
            anyhow::bail!("expected domestic account");
        };
        assert_eq!(account.account_number, "000123456789");
        Ok(())
    }

    #[test]
    fn invalid_forms_fail_with_typed_validation_errors() {
        let cases = [
            (
                SecretFormFields::Person({
                    let mut form = person_form();
                    form.given_name = String::new();
                    form.family_name = String::new();
                    form
                }),
                ValidationError::PersonNameRequired,
            ),
            (
                SecretFormFields::Address({
                    let mut form = address_form();
                    form.address_line1 = " ".to_owned();
                    form
                }),
                ValidationError::AddressLine1Required,
            ),
            (
                SecretFormFields::IdentityDocument({
                    let mut form = document_form();
                    form.expiry_date = "2020-01-01".to_owned();
                    form
                }),
                ValidationError::IdentityDocumentExpiryBeforeIssue,
            ),
            (
                SecretFormFields::InternationalAccount({
                    let mut form = international_form();
                    form.iban = "DE89370400440532013001".to_owned();
                    form
                }),
                ValidationError::InternationalAccountIbanInvalid,
            ),
            (
                SecretFormFields::InternationalAccount({
                    let mut form = international_form();
                    form.swift_bic = "COBADE".to_owned();
                    form
                }),
                ValidationError::SwiftBicInvalid,
            ),
            (
                SecretFormFields::DomesticAccount({
                    let mut form = domestic_form();
                    form.routing_number = "011000016".to_owned();
                    form
                }),
                ValidationError::RoutingNumberInvalid,
            ),
            (
                SecretFormFields::DomesticAccount({
                    let mut form = domestic_form();
                    form.account_number = "123".to_owned();
                    form
                }),
                ValidationError::DomesticAccountNumberInvalid,
            ),
        ];
        for (fields, expected) in cases {
            assert!(matches!(
                SecretPayloadYaml::try_from(&fields),
                Err(SecretPayloadError::Validation(error)) if error == expected
            ));
        }
    }

    #[test]
    fn decrypt_path_revalidates_and_rejects_unknown_or_invalid_payloads() {
        let invalid_iban =
            "accountHolder: Ada\nbankName: Bank\niban: GB82WEST12345698765433\nswiftBic: ''\n";
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::InternationalAccount, invalid_iban),
            Err(SecretPayloadError::Validation(
                ValidationError::InternationalAccountIbanInvalid
            ))
        ));
        let old_bank_shape = "accountHolder: Ada\nbankName: Bank\naccountNumber: GB82WEST12345698765432\nroutingCode: ''\n";
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::InternationalAccount, old_bank_shape),
            Err(SecretPayloadError::InvalidInternationalAccount)
        ));
        let invalid_routing = "accountHolder: Ada\nbankName: Bank\naccountNumber: '123456789'\nroutingNumber: '021000022'\n";
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::DomesticAccount, invalid_routing),
            Err(SecretPayloadError::Validation(
                ValidationError::RoutingNumberInvalid
            ))
        ));
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::DomesticAccount, "accountHolder: Ada\n"),
            Err(SecretPayloadError::InvalidDomesticAccount)
        ));
        let unknown_field = "givenName: Ada\nmiddleName: ''\nfamilyName: ''\nbirthDate: ''\nemail: ''\nmobilePhone: ''\nhomePhone: ''\nworkPhone: ''\nnickname: Countess\n";
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::Person, unknown_field),
            Err(SecretPayloadError::InvalidPerson)
        ));
        let unknown_kind = "kind: visa\nnumber: X1\nissuingCountry: ''\nissueDate: ''\nexpiryDate: ''\nnameAsPrinted: ''\n";
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::IdentityDocument, unknown_kind),
            Err(SecretPayloadError::InvalidIdentityDocument)
        ));
        assert!(matches!(
            SecretValue::from_yaml_str(SecretType::Address, "label: Home\n"),
            Err(SecretPayloadError::InvalidAddress)
        ));
    }

    #[test]
    fn forms_deserialize_from_camel_case_dto_and_redact_debug() -> anyhow::Result<()> {
        let form: IdentityDocumentSecretForm = serde_json::from_value(serde_json::json!({
            "kind": "drivers-license",
            "number": "D1234567",
            "issuer": "",
            "issuingCountry": "US",
            "issueDate": "",
            "expiryDate": "",
            "nameAsPrinted": "ADA LOVELACE",
        }))?;
        assert_eq!(form.kind, IdentityDocumentKind::DriversLicense);
        assert_eq!(
            format!("{form:?}"),
            "IdentityDocumentSecretForm { kind: DriversLicense, .. }"
        );
        let international: InternationalAccountSecretForm =
            serde_json::from_value(serde_json::json!({
                "accountHolder": "Ada", "bankName": "Bank", "iban": "DE89", "swiftBic": "",
            }))?;
        assert_eq!(international.iban, "DE89");
        let domestic: DomesticAccountSecretForm = serde_json::from_value(serde_json::json!({
            "accountHolder": "Ada", "bankName": "Bank", "accountNumber": "1234",
            "routingNumber": "011000015",
        }))?;
        assert_eq!(domestic.routing_number, "011000015");
        assert!(
            serde_json::from_value::<InternationalAccountSecretForm>(serde_json::json!({
                "accountHolder": "", "bankName": "", "iban": "", "swiftBic": "",
                "accountNumber": "extra"
            }))
            .is_err()
        );
        assert!(
            serde_json::from_value::<DomesticAccountSecretForm>(serde_json::json!({
                "accountHolder": "", "bankName": "", "accountNumber": "1", "routingCode": ""
            }))
            .is_err()
        );
        for debug in [
            format!(
                "{:?}",
                SecretFormFields::InternationalAccount(international_form())
            ),
            format!("{:?}", SecretFormFields::DomesticAccount(domestic_form())),
        ] {
            assert!(!debug.contains("3704"));
            assert!(!debug.contains("6789"));
            assert!(!debug.contains("Ada"));
        }
        Ok(())
    }
}
