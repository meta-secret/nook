//! Explicit-reveal detail view of one decrypted personal-data record.
//!
//! The view exists only for the immediate display, edit, or copy interaction.
//! It carries every plaintext field plus masked numbers for the default
//! collapsed presentation, and is zeroized after crossing the WASM boundary.

use crate::errors::SecretPayloadError;
use crate::{
    AddressSecret, DomesticAccountSecret, IdentityDocumentKind, IdentityDocumentSecret,
    InternationalAccountSecret, PersonSecret, SecretType, SecretValue,
};
use serde::Serialize;
use std::fmt;
use tsify::Tsify;
use zeroize::Zeroize;

/// Detail fields of one personal-data record, discriminated by `kind`.
#[derive(Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum PersonalDataView {
    Person(PersonView),
    Address(AddressView),
    IdentityDocument(IdentityDocumentView),
    InternationalAccount(InternationalAccountView),
    DomesticAccount(DomesticAccountView),
}

#[derive(Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct PersonView {
    pub given_name: String,
    pub middle_name: String,
    pub family_name: String,
    pub full_name: String,
    pub birth_date: String,
    pub email: String,
    pub mobile_phone: String,
    pub home_phone: String,
    pub work_phone: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct AddressView {
    pub label: String,
    pub address_line1: String,
    pub address_line2: String,
    pub city: String,
    pub region: String,
    pub postal_code: String,
    pub country: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct IdentityDocumentView {
    pub document_kind: IdentityDocumentKind,
    pub number: String,
    pub masked_number: String,
    pub issuer: String,
    pub issuing_country: String,
    pub issue_date: String,
    pub expiry_date: String,
    pub name_as_printed: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct InternationalAccountView {
    pub account_holder: String,
    pub bank_name: String,
    pub iban: String,
    pub masked_number: String,
    pub swift_bic: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Tsify)]
#[serde(rename_all = "camelCase")]
pub struct DomesticAccountView {
    pub account_holder: String,
    pub bank_name: String,
    pub account_number: String,
    pub masked_number: String,
    pub routing_number: String,
}

impl TryFrom<&SecretValue> for PersonalDataView {
    type Error = SecretPayloadError;

    /// Build the detail view of a personal-data record.
    ///
    /// Credit cards keep their dedicated record getters; every other non-personal
    /// type fails with `PersonalDataViewUnavailable`.
    fn try_from(value: &SecretValue) -> Result<Self, Self::Error> {
        match value {
            SecretValue::Person(person) => Ok(Self::from(person)),
            SecretValue::Address(address) => Ok(Self::from(address)),
            SecretValue::IdentityDocument(document) => Ok(Self::from(document)),
            SecretValue::InternationalAccount(account) => Ok(Self::from(account)),
            SecretValue::DomesticAccount(account) => Ok(Self::from(account)),
            SecretValue::Login(_)
            | SecretValue::ApiKey(_)
            | SecretValue::SeedPhrase(_)
            | SecretValue::SecureNote(_)
            | SecretValue::Passkey(_)
            | SecretValue::Authenticator(_)
            | SecretValue::CreditCard(_)
            | SecretValue::FileAttachment(_) => {
                Err(SecretPayloadError::PersonalDataViewUnavailable {
                    secret_type: SecretType::from(value),
                })
            }
        }
    }
}

impl From<&PersonSecret> for PersonalDataView {
    fn from(person: &PersonSecret) -> Self {
        Self::Person(PersonView {
            given_name: person.given_name.clone(),
            middle_name: person.middle_name.clone(),
            family_name: person.family_name.clone(),
            full_name: person.full_name(),
            birth_date: person.birth_date.clone(),
            email: person.email.clone(),
            mobile_phone: person.mobile_phone.clone(),
            home_phone: person.home_phone.clone(),
            work_phone: person.work_phone.clone(),
        })
    }
}

impl From<&AddressSecret> for PersonalDataView {
    fn from(address: &AddressSecret) -> Self {
        Self::Address(AddressView {
            label: address.label.clone(),
            address_line1: address.address_line1.clone(),
            address_line2: address.address_line2.clone(),
            city: address.city.clone(),
            region: address.region.clone(),
            postal_code: address.postal_code.clone(),
            country: address.country.clone(),
        })
    }
}

impl From<&IdentityDocumentSecret> for PersonalDataView {
    fn from(document: &IdentityDocumentSecret) -> Self {
        Self::IdentityDocument(IdentityDocumentView {
            document_kind: document.kind,
            number: document.number.clone(),
            masked_number: document.masked_number(),
            issuer: document.issuer.clone(),
            issuing_country: document.issuing_country.clone(),
            issue_date: document.issue_date.clone(),
            expiry_date: document.expiry_date.clone(),
            name_as_printed: document.name_as_printed.clone(),
        })
    }
}

impl From<&InternationalAccountSecret> for PersonalDataView {
    fn from(account: &InternationalAccountSecret) -> Self {
        Self::InternationalAccount(InternationalAccountView {
            account_holder: account.account_holder.clone(),
            bank_name: account.bank_name.clone(),
            iban: account.iban.clone(),
            masked_number: account.masked_number(),
            swift_bic: account.swift_bic.clone(),
        })
    }
}

impl From<&DomesticAccountSecret> for PersonalDataView {
    fn from(account: &DomesticAccountSecret) -> Self {
        Self::DomesticAccount(DomesticAccountView {
            account_holder: account.account_holder.clone(),
            bank_name: account.bank_name.clone(),
            account_number: account.account_number.clone(),
            masked_number: account.masked_number(),
            routing_number: account.routing_number.clone(),
        })
    }
}

impl Drop for PersonalDataView {
    fn drop(&mut self) {
        self.zeroize();
    }
}

impl Zeroize for PersonalDataView {
    fn zeroize(&mut self) {
        match self {
            Self::Person(view) => {
                view.given_name.zeroize();
                view.middle_name.zeroize();
                view.family_name.zeroize();
                view.full_name.zeroize();
                view.birth_date.zeroize();
                view.email.zeroize();
                view.mobile_phone.zeroize();
                view.home_phone.zeroize();
                view.work_phone.zeroize();
            }
            Self::Address(view) => {
                view.label.zeroize();
                view.address_line1.zeroize();
                view.address_line2.zeroize();
                view.city.zeroize();
                view.region.zeroize();
                view.postal_code.zeroize();
                view.country.zeroize();
            }
            Self::IdentityDocument(view) => {
                view.number.zeroize();
                view.masked_number.zeroize();
                view.issuer.zeroize();
                view.issuing_country.zeroize();
                view.issue_date.zeroize();
                view.expiry_date.zeroize();
                view.name_as_printed.zeroize();
            }
            Self::InternationalAccount(view) => {
                view.account_holder.zeroize();
                view.bank_name.zeroize();
                view.iban.zeroize();
                view.masked_number.zeroize();
                view.swift_bic.zeroize();
            }
            Self::DomesticAccount(view) => {
                view.account_holder.zeroize();
                view.bank_name.zeroize();
                view.account_number.zeroize();
                view.masked_number.zeroize();
                view.routing_number.zeroize();
            }
        }
    }
}

impl fmt::Debug for PersonalDataView {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self {
            Self::Person(_) => "Person",
            Self::Address(_) => "Address",
            Self::IdentityDocument(_) => "IdentityDocument",
            Self::InternationalAccount(_) => "InternationalAccount",
            Self::DomesticAccount(_) => "DomesticAccount",
        };
        formatter
            .debug_struct("PersonalDataView")
            .field("kind", &kind)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::PersonalDataView;
    use crate::errors::SecretPayloadError;
    use crate::{
        CreditCardFields, CreditCardSecret, DomesticAccountFields, DomesticAccountSecret,
        IdentityDocumentFields, IdentityDocumentKind, IdentityDocumentSecret,
        InternationalAccountFields, InternationalAccountSecret, LoginSecret, SecretType,
        SecretValue,
    };
    use zeroize::Zeroize;

    #[test]
    fn document_view_carries_full_and_masked_number_under_kind_tag() -> anyhow::Result<()> {
        let value = SecretValue::IdentityDocument(IdentityDocumentSecret::try_from(
            IdentityDocumentFields {
                kind: IdentityDocumentKind::DriversLicense,
                issuer: "",
                number: "D1234567",
                issuing_country: "US",
                issue_date: "",
                expiry_date: "2031-05-01",
                name_as_printed: "ADA LOVELACE",
            },
        )?);
        let view = PersonalDataView::try_from(&value)?;
        assert_eq!(
            serde_json::to_value(&view)?,
            serde_json::json!({
                "kind": "identity-document",
                "documentKind": "drivers-license",
                "number": "D1234567",
                "maskedNumber": "•••• 4567",
                "issuer": "",
                "issuingCountry": "US",
                "issueDate": "",
                "expiryDate": "2031-05-01",
                "nameAsPrinted": "ADA LOVELACE",
            })
        );
        assert_eq!(
            format!("{view:?}"),
            "PersonalDataView { kind: \"IdentityDocument\", .. }"
        );
        Ok(())
    }

    #[test]
    fn international_view_masks_iban_and_zeroizes_every_field() -> anyhow::Result<()> {
        let value = SecretValue::InternationalAccount(InternationalAccountSecret::try_from(
            InternationalAccountFields {
                account_holder: "Ada Lovelace",
                bank_name: "Analytical Bank",
                iban: "GB82WEST12345698765432",
                swift_bic: "nwbkgb2l",
            },
        )?);
        let mut view = PersonalDataView::try_from(&value)?;
        assert_eq!(
            serde_json::to_value(&view)?,
            serde_json::json!({
                "kind": "international-account",
                "accountHolder": "Ada Lovelace",
                "bankName": "Analytical Bank",
                "iban": "GB82WEST12345698765432",
                "maskedNumber": "•••• 5432",
                "swiftBic": "NWBKGB2L",
            })
        );
        view.zeroize();
        let PersonalDataView::InternationalAccount(account) = &view else {
            anyhow::bail!("expected international account view");
        };
        assert!(account.iban.is_empty());
        assert!(account.masked_number.is_empty());
        assert!(account.swift_bic.is_empty());
        assert!(account.account_holder.is_empty());
        Ok(())
    }

    #[test]
    fn domestic_view_masks_account_number_and_zeroizes_every_field() -> anyhow::Result<()> {
        let value =
            SecretValue::DomesticAccount(DomesticAccountSecret::try_from(DomesticAccountFields {
                account_holder: "Ada Lovelace",
                bank_name: "Federal Bank",
                account_number: "000123456789",
                routing_number: "021000021",
            })?);
        let mut view = PersonalDataView::try_from(&value)?;
        assert_eq!(
            serde_json::to_value(&view)?,
            serde_json::json!({
                "kind": "domestic-account",
                "accountHolder": "Ada Lovelace",
                "bankName": "Federal Bank",
                "accountNumber": "000123456789",
                "maskedNumber": "•••• 6789",
                "routingNumber": "021000021",
            })
        );
        assert_eq!(
            format!("{view:?}"),
            "PersonalDataView { kind: \"DomesticAccount\", .. }"
        );
        view.zeroize();
        let PersonalDataView::DomesticAccount(account) = &view else {
            anyhow::bail!("expected domestic account view");
        };
        assert!(account.account_number.is_empty());
        assert!(account.masked_number.is_empty());
        assert!(account.routing_number.is_empty());
        Ok(())
    }

    #[test]
    fn non_personal_records_have_no_personal_view() -> anyhow::Result<()> {
        let login = SecretValue::Login(LoginSecret {
            website_url: "https://example.com".to_owned(),
            username: "ada".to_owned(),
            password: "pw".to_owned(),
            notes: String::new(),
        });
        let card = SecretValue::CreditCard(CreditCardSecret::try_from(CreditCardFields {
            title: "Card",
            cardholder_name: "",
            number: "4111111111111111",
            expiration_month: "",
            expiration_year: "",
            cvv: "",
            notes: "",
        })?);
        for (value, secret_type) in [(login, SecretType::Login), (card, SecretType::CreditCard)] {
            assert!(matches!(
                PersonalDataView::try_from(&value),
                Err(SecretPayloadError::PersonalDataViewUnavailable { secret_type: actual })
                    if actual == secret_type
            ));
        }
        Ok(())
    }
}
