#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! A manifest directory is usable only after every page has been validated.
use super::{
    DigestKey, S3HeadNamespace, S3HeadPayload, S3ListObjects, S3ListPage, S3PublisherHeads,
    S3RequestFailure, S3Response, Validator,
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

pub struct S3ManifestPages {
    listing: S3ListObjects,
    seen: BTreeSet<String>,
    inventory: S3PublisherHeads,
}

pub enum S3ManifestPage {
    More(S3ManifestPages),
    Complete(S3PublisherHeads),
}

impl S3ManifestPages {
    #[must_use]
    pub fn listing(&self) -> S3ListObjects {
        self.listing.clone()
    }

    pub fn accept(mut self, response: S3Response) -> Result<S3ManifestPage, S3RequestFailure> {
        let body = response.successful_body()?;
        S3HeadPayload::Listing.check_chunk(&[], &body)?;
        let page: Listing =
            de::from_reader(body.as_ref()).map_err(|_| S3RequestFailure::MalformedResponse)?;
        if self
            .inventory
            .validators
            .len()
            .saturating_add(page.entries.len())
            > MAX_PUBLISHERS
        {
            return Err(S3RequestFailure::MalformedResponse);
        }
        for entry in page.entries {
            let publisher = DigestKey::listed(&entry.key, &self.listing.prefix)?;
            let validator = Validator::try_from(entry.tag)?;
            if self
                .inventory
                .validators
                .insert(publisher, validator)
                .is_some()
            {
                return Err(S3RequestFailure::MalformedResponse);
            }
        }
        match (page.truncated, page.next.is_empty()) {
            (false, true) => Ok(S3ManifestPage::Complete(self.inventory)),
            (true, false) => {
                if self.seen.len() + 1 >= MAX_PAGES
                    || page.next.len() > 4096
                    || !self.seen.insert(page.next.clone())
                {
                    return Err(S3RequestFailure::MalformedResponse);
                }
                self.listing.page = S3ListPage::After(page.next);
                Ok(S3ManifestPage::More(self))
            }
            (true, true) | (false, false) => Err(S3RequestFailure::MalformedResponse),
        }
    }
}

impl S3HeadNamespace<'_> {
    #[must_use]
    pub fn pages(self) -> S3ManifestPages {
        S3ManifestPages {
            listing: self.listing(),
            seen: BTreeSet::new(),
            inventory: S3PublisherHeads {
                generation: self.generation(),
                validators: BTreeMap::new(),
            },
        }
    }
}
