#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! A manifest directory is usable only after every page has been validated.
use super::{
    DigestKey, S3HeadNamespace, S3HeadPayload, S3HeadScope, S3ListObjects, S3ListPage,
    S3PublisherHeads, S3RequestFailure, S3Response, Validator,
};
use quick_xml::de;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
pub(super) const MAX_PUBLISHERS: usize = 4096;
const MAX_PAGES: usize = 128;
#[derive(Deserialize)]
struct Listing {
    #[serde(rename = "IsTruncated")]
    truncated: bool,
    #[serde(rename = "NextContinuationToken", default)]
    next: String,
    #[serde(rename = "Contents", default)]
    entries: Vec<Entry>,
}
#[derive(Deserialize)]
struct Entry {
    #[serde(rename = "Key")]
    key: String,
    #[serde(rename = "ETag")]
    tag: String,
}

/// The provider wire format permits contradictory pagination fields.
/// A complete page cannot carry a token and only nonempty bounded tokens
/// can advance the manifest inventory.
enum PageBoundary {
    Complete,
    Continue(String),
}

struct ManifestPage {
    entries: Vec<Entry>,
    boundary: PageBoundary,
}

impl TryFrom<S3Response> for Listing {
    type Error = S3RequestFailure;

    fn try_from(response: S3Response) -> Result<Self, Self::Error> {
        response.require_success()?;
        S3HeadPayload::Listing.check_chunk(&[], &response.body)?;
        de::from_reader(response.body.as_ref()).map_err(|_| S3RequestFailure::MalformedResponse)
    }
}

impl TryFrom<Listing> for ManifestPage {
    type Error = S3RequestFailure;

    fn try_from(page: Listing) -> Result<Self, Self::Error> {
        let boundary = match (page.truncated, page.next.len()) {
            (false, 0) => PageBoundary::Complete,
            (true, 1..=4096) => PageBoundary::Continue(page.next),
            _ => return Err(S3RequestFailure::MalformedResponse),
        };
        Ok(Self {
            entries: page.entries,
            boundary,
        })
    }
}

/// The partial map is deliberately not a publisher inventory. Only a
/// terminal page can supply a value accepted by publication or rollback checks.
pub struct S3ManifestPages {
    listing: S3ListObjects,
    seen: BTreeSet<String>,
    scope: S3HeadScope,
    validators: BTreeMap<DigestKey, Validator>,
}

pub enum S3ManifestPage {
    More(S3ManifestPages),
    Complete(S3PublisherHeads),
}

impl S3ManifestPages {
    #[must_use]
    pub const fn listing(&self) -> &S3ListObjects {
        &self.listing
    }

    pub fn accept(mut self, response: S3Response) -> Result<S3ManifestPage, S3RequestFailure> {
        let page = ManifestPage::try_from(Listing::try_from(response)?)?;
        if self.validators.len().saturating_add(page.entries.len()) > MAX_PUBLISHERS {
            return Err(S3RequestFailure::MalformedResponse);
        }
        for entry in page.entries {
            let publisher = DigestKey::listed(&entry.key, &self.listing.prefix)?;
            let validator = Validator::try_from(entry.tag)?;
            if self.validators.insert(publisher, validator).is_some() {
                return Err(S3RequestFailure::MalformedResponse);
            }
        }
        match page.boundary {
            PageBoundary::Complete => Ok(S3ManifestPage::Complete(S3PublisherHeads {
                scope: self.scope,
                validators: self.validators,
            })),
            PageBoundary::Continue(next) => {
                if self.seen.len() + 1 >= MAX_PAGES || !self.seen.insert(next.clone()) {
                    return Err(S3RequestFailure::MalformedResponse);
                }
                self.listing.page = S3ListPage::After(next);
                Ok(S3ManifestPage::More(self))
            }
        }
    }
}

impl From<S3HeadNamespace<'_>> for S3ManifestPages {
    fn from(namespace: S3HeadNamespace<'_>) -> Self {
        S3ManifestPages {
            listing: namespace.listing(),
            seen: BTreeSet::new(),
            scope: namespace.scope(),
            validators: BTreeMap::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{AppId, KeyringId, PlacedNamespace, S3Connection};
    use http::StatusCode;

    #[test]
    fn full_directory_allows_updates_but_cannot_create_an_unreadable_extra_publisher()
    -> anyhow::Result<()> {
        let connection = S3Connection::fixture()?;
        let placed = PlacedNamespace::from(KeyringId::parse("idn_abcdefghijk")?);
        let scope = S3HeadNamespace {
            connection: &connection,
            placed: &placed,
        };
        let known = AppId::parse("0123456789abcdef")?;
        let unknown = AppId::parse("fedcba9876543210")?;
        let S3ManifestPage::Complete(mut full) =
            S3ManifestPages::from(scope).accept(S3Response {
                status: StatusCode::OK,
                body: "<ListBucketResult><IsTruncated>false</IsTruncated></ListBucketResult>"
                    .into(),
            })?
        else {
            anyhow::bail!("expected complete publisher inventory");
        };
        let publisher = scope.publisher(&full, &known)?.address.publisher;
        full.validators
            .insert(publisher, Validator::try_from("\"known\"".to_owned())?);
        for index in 1..MAX_PUBLISHERS {
            full.validators.insert(
                DigestKey::hash(index.to_be_bytes()),
                Validator::try_from("\"existing\"".to_owned())?,
            );
        }
        assert!(!scope.publisher(&full, &known)?.is_missing());
        assert!(matches!(
            scope.publisher(&full, &unknown),
            Err(S3RequestFailure::ManifestConflict)
        ));
        Ok(())
    }

    #[test]
    fn cycling_manifest_pages_never_return_partial_inventory() -> anyhow::Result<()> {
        let connection = S3Connection::fixture()?;
        let placed = PlacedNamespace::from(KeyringId::parse("idn_abcdefghijk")?);
        let scope = S3HeadNamespace {
            connection: &connection,
            placed: &placed,
        };
        let page = |token: &str| {
            S3Response {
            status:StatusCode::OK,
            body:format!("<ListBucketResult><IsTruncated>true</IsTruncated><NextContinuationToken>{token}</NextContinuationToken></ListBucketResult>").into(),
        }
        };
        let S3ManifestPage::More(next) = S3ManifestPages::from(scope).accept(page("one"))? else {
            anyhow::bail!("missing continuation")
        };
        let S3ManifestPage::More(last) = next.accept(page("two"))? else {
            anyhow::bail!("missing continuation")
        };
        assert!(last.accept(page("one")).is_err());
        Ok(())
    }
}
