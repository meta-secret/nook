#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
//! What an S3 answer means for the request that received it.
//!
//! - A missing object (`404`) is absent, not a failure.
//! - A create-only write that finds its key taken (`412`) is settled the way
//!   the local-folder provider settles an existing event file.
//! - Every `403`, whatever its body, is one typed "this key has no access to
//!   the vault folder" failure: a refused, unknown, or mis-signed key alike.
//! - Anything else keeps only its provider failure category and status. An
//!   error body is never read: its message can name keys.

use std::{io::ErrorKind, str};

use bytes::Bytes;
use http::StatusCode;

use nook_auth2::JsonInputError;
use nook_event_log::EventError;
use quick_xml::{DeError, Error as XmlError, de};
use serde::Deserialize;

use crate::errors::RejectedS3Status;
use crate::{
    AnswerDefect, EventId, EventStorageBytes, ProtocolViolation, ProviderAnswer, ProviderFailure,
    ProviderFailureCause, ProviderRequest, S3Request,
};

/// One answer to one request, as the transport received it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3Response {
    pub status: StatusCode,
    pub body: Bytes,
}

/// What reading one object found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum S3ObjectRead {
    Found(EventStorageBytes),
    Absent,
}

/// What a create-only write did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum S3ObjectWrite {
    Created,
    /// The key was taken; read it and settle with [`S3ExistingEvent`].
    AlreadyExists,
}

/// What deleting one object did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum S3ObjectDeletion {
    Deleted,
    Absent,
}

/// Whether more pages follow a listing page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum S3ListingContinuation {
    Complete,
    /// The opaque token S3 continues the listing after.
    Continues(String),
}

/// One page of a `ListObjectsV2` answer: the keys and folders it listed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct S3ObjectListing {
    pub keys: Vec<String>,
    pub folders: Vec<String>,
    pub continuation: S3ListingContinuation,
}

/// Listing diagnostics must not repeat provider-controlled names or data.
#[derive(Debug, thiserror::Error)]
pub enum ListingFailure {
    #[error("S3 listing parser rejected the document")]
    Parser(#[source] DeError),
    #[error("Invalid S3 listing field")]
    Field,
    #[error("Unexpected S3 listing element")]
    MixedContent,
    #[error("Invalid S3 listing structure")]
    Structure,
    #[error("Invalid S3 listing attribute")]
    Attribute,
    #[error("Invalid S3 listing escape")]
    Escape,
    #[error("Invalid S3 listing namespace")]
    Namespace,
    #[error("S3 listing could not be read")]
    Read(ErrorKind),
}

impl From<DeError> for S3RequestFailure {
    fn from(error: DeError) -> Self {
        Self::Listing(match error {
            DeError::Custom(_) => ListingFailure::Field,
            DeError::MixedContent(_) => ListingFailure::MixedContent,
            DeError::InvalidXml(XmlError::Io(cause)) => ListingFailure::Read(cause.kind()),
            DeError::InvalidXml(XmlError::IllFormed(_)) => ListingFailure::Structure,
            DeError::InvalidXml(XmlError::InvalidAttr(_)) => ListingFailure::Attribute,
            DeError::InvalidXml(XmlError::Escape(_)) => ListingFailure::Escape,
            DeError::InvalidXml(XmlError::Namespace(_)) => ListingFailure::Namespace,
            DeError::InvalidXml(XmlError::Syntax(_) | XmlError::Encoding(_))
            | DeError::KeyNotRead
            | DeError::UnexpectedEof
            | DeError::TooManyEvents(_)
            | DeError::TooDeeplyNested(_) => ListingFailure::Parser(error),
        })
    }
}

/// Why a request failed.
#[derive(Debug, thiserror::Error)]
pub enum S3RequestFailure {
    #[error("S3 manifest operation timed out")]
    HeadTimeout,
    #[error("S3 publisher manifest regressed")]
    ManifestRollback,
    #[error("S3 publisher manifest changed concurrently")]
    ManifestConflict,
    /// A status the request did not expect, never its body. A `403` means
    /// the server refused this key, did not know it, rejected its signature,
    /// or gave it no access to the bucket and prefix.
    #[error("{}", RejectedS3Status::from(.0))]
    Answered(ProviderAnswer),
    /// A successful answer whose body is not what the request returns.
    #[error("S3 response could not be read")]
    MalformedResponse,
    #[error("S3 response could not be read")]
    Listing(#[source] ListingFailure),
    #[error("S3 response could not be read")]
    Manifest(#[from] EventError),
    #[error("S3 response could not be read")]
    Decode(#[source] JsonInputError),
    #[error("S3 response could not be read")]
    Encode(#[source] serde_json::Error),
    /// A successful answer whose body is not UTF-8 text.
    #[error("S3 response is not UTF-8 text")]
    NotUtf8Response(#[from] str::Utf8Error),
    /// Different bytes sit at the event's content address: corruption.
    #[error("S3 event {event_id} already exists with different content")]
    EventContentDiverged { event_id: EventId },
    /// The write found the key taken, but reading it found nothing.
    #[error("S3 reported event {event_id} as stored, but it could not be read back")]
    EventConflictUnresolved { event_id: EventId },
}

impl S3RequestFailure {
    /// This failure of one request site, without the event it concerned.
    #[must_use]
    pub fn provider_failure(&self, request: S3Request) -> ProviderFailure {
        let cause = match self {
            Self::Answered(answer) => ProviderFailureCause::Answered(*answer),
            Self::HeadTimeout => {
                ProviderFailureCause::Protocol(ProtocolViolation::ManifestHeadTimeout)
            }
            Self::ManifestRollback => {
                ProviderFailureCause::Protocol(ProtocolViolation::ManifestRollback)
            }
            Self::ManifestConflict => {
                ProviderFailureCause::Protocol(ProtocolViolation::ManifestConflict)
            }
            Self::MalformedResponse
            | Self::Listing(_)
            | Self::Manifest(_)
            | Self::Decode(_)
            | Self::Encode(_) => {
                ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape)
            }
            Self::NotUtf8Response(_) => {
                ProviderFailureCause::MalformedAnswer(AnswerDefect::NotUtf8)
            }
            Self::EventContentDiverged { .. } => {
                ProviderFailureCause::Protocol(ProtocolViolation::EventContentDiverged)
            }
            Self::EventConflictUnresolved { .. } => {
                ProviderFailureCause::Protocol(ProtocolViolation::EventConflictUnresolved)
            }
        };
        ProviderFailure {
            request: ProviderRequest::S3(request),
            cause,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListedObjectXml {
    key: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct ListedFolderXml {
    prefix: String,
}

/// One element of a `ListBucketResult`, in document order.
#[derive(Deserialize)]
enum ListBucketElement {
    IsTruncated(bool),
    NextContinuationToken(String),
    Contents(ListedObjectXml),
    CommonPrefixes(ListedFolderXml),
    /// Every element a listing does not use.
    #[serde(other)]
    Unrelated,
}

/// A `ListBucketResult`: its elements, whichever it holds.
#[derive(Deserialize)]
struct ListBucketResultXml {
    #[serde(rename = "$value")]
    elements: Vec<ListBucketElement>,
}

/// What a page has said about its truncation so far.
enum PageTruncation {
    Unstated,
    Stated(bool),
}

/// The continuation token a page has carried so far.
enum PageToken {
    Absent,
    Present(String),
}

/// A listing page as its elements are read.
struct S3ListingPage {
    keys: Vec<String>,
    folders: Vec<String>,
    truncation: PageTruncation,
    token: PageToken,
}

impl TryFrom<S3ListingPage> for S3ObjectListing {
    type Error = S3RequestFailure;

    /// A page must say whether it is truncated, and a truncated page must
    /// carry a token to continue it.
    fn try_from(page: S3ListingPage) -> Result<Self, Self::Error> {
        let continuation = match (page.truncation, page.token) {
            (PageTruncation::Stated(false), _) => S3ListingContinuation::Complete,
            (PageTruncation::Stated(true), PageToken::Present(token)) => match token.as_str() {
                "" => return Err(S3RequestFailure::MalformedResponse),
                _ => S3ListingContinuation::Continues(token),
            },
            (PageTruncation::Stated(true), PageToken::Absent) | (PageTruncation::Unstated, _) => {
                return Err(S3RequestFailure::MalformedResponse);
            }
        };
        Ok(S3ObjectListing {
            keys: page.keys,
            folders: page.folders,
            continuation,
        })
    }
}

impl S3ListingPage {
    const EMPTY: Self = Self {
        keys: Vec::new(),
        folders: Vec::new(),
        truncation: PageTruncation::Unstated,
        token: PageToken::Absent,
    };

    fn with(mut self, element: ListBucketElement) -> Result<Self, S3RequestFailure> {
        match element {
            ListBucketElement::IsTruncated(truncated) => {
                if let PageTruncation::Stated(_) = self.truncation {
                    return Err(S3RequestFailure::MalformedResponse);
                }
                self.truncation = PageTruncation::Stated(truncated);
            }
            ListBucketElement::NextContinuationToken(token) => {
                if let PageToken::Present(_) = self.token {
                    return Err(S3RequestFailure::MalformedResponse);
                }
                self.token = PageToken::Present(token);
            }
            ListBucketElement::Contents(object) => self.keys.push(object.key),
            ListBucketElement::CommonPrefixes(folder) => self.folders.push(folder.prefix),
            ListBucketElement::Unrelated => {}
        }
        Ok(self)
    }
}

impl S3Response {
    /// Reject a denied request before any protocol decoder sees its body.
    pub(super) fn require_success(&self) -> Result<(), S3RequestFailure> {
        self.status
            .is_success()
            .then_some(())
            .ok_or_else(|| S3RequestFailure::from(self))
    }
}

impl From<&S3Response> for S3RequestFailure {
    /// Any status a request did not expect keeps only its status and meaning,
    /// never its body.
    fn from(response: &S3Response) -> Self {
        S3RequestFailure::Answered(ProviderAnswer::from(response.status))
    }
}

impl TryFrom<S3Response> for S3ObjectRead {
    type Error = S3RequestFailure;

    /// Classify the answer to `GetObject`.
    fn try_from(response: S3Response) -> Result<Self, Self::Error> {
        match response.status {
            status if status.is_success() => Ok(S3ObjectRead::Found(EventStorageBytes::from(
                Vec::from(response.body),
            ))),
            StatusCode::NOT_FOUND => Ok(S3ObjectRead::Absent),
            _ => Err(S3RequestFailure::from(&response)),
        }
    }
}

impl TryFrom<S3Response> for S3ObjectWrite {
    type Error = S3RequestFailure;

    /// Classify the answer to a create-only `PutObject`.
    fn try_from(response: S3Response) -> Result<Self, Self::Error> {
        match response.status {
            status if status.is_success() => Ok(S3ObjectWrite::Created),
            StatusCode::PRECONDITION_FAILED => Ok(S3ObjectWrite::AlreadyExists),
            _ => Err(S3RequestFailure::from(&response)),
        }
    }
}

impl TryFrom<S3Response> for S3ObjectDeletion {
    type Error = S3RequestFailure;

    /// Classify the answer to `DeleteObject`.
    fn try_from(response: S3Response) -> Result<Self, Self::Error> {
        match response.status {
            status if status.is_success() => Ok(S3ObjectDeletion::Deleted),
            StatusCode::NOT_FOUND => Ok(S3ObjectDeletion::Absent),
            _ => Err(S3RequestFailure::from(&response)),
        }
    }
}

impl TryFrom<S3Response> for S3ObjectListing {
    type Error = S3RequestFailure;

    /// Classify the answer to `ListObjectsV2` and read its page.
    fn try_from(response: S3Response) -> Result<Self, Self::Error> {
        response.require_success()?;
        let text = str::from_utf8(&response.body)?;
        let page: ListBucketResultXml = de::from_str(text)?;
        page.elements
            .into_iter()
            .try_fold(S3ListingPage::EMPTY, S3ListingPage::with)?
            .try_into()
    }
}

impl TryFrom<S3Response> for () {
    type Error = S3RequestFailure;

    /// Manifest PUTs never settle an existing immutable event.
    fn try_from(response: S3Response) -> Result<Self, Self::Error> {
        response.require_success()
    }
}

/// A create-only write found the event's key already taken.
#[derive(Clone, Copy)]
pub struct S3ExistingEvent<'a> {
    pub event_id: &'a EventId,
    pub requested: &'a EventStorageBytes,
}

impl S3ExistingEvent<'_> {
    /// Settle it with what reading the key found, as the local-folder provider
    /// settles an existing event file: the same bytes mean the event is
    /// already stored; any other bytes are corruption and fail the write.
    pub fn settle(self, stored: S3ObjectRead) -> Result<(), S3RequestFailure> {
        match stored {
            S3ObjectRead::Found(bytes) if bytes == *self.requested => Ok(()),
            S3ObjectRead::Found(_) => Err(S3RequestFailure::EventContentDiverged {
                event_id: self.event_id.clone(),
            }),
            S3ObjectRead::Absent => Err(S3RequestFailure::EventConflictUnresolved {
                event_id: self.event_id.clone(),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use bytes::Bytes;
    use http::StatusCode;
    use nook_i18n::keys;
    use std::{error::Error, str::Utf8Error};

    use super::{
        S3ExistingEvent, S3ListingContinuation, S3ObjectDeletion, S3ObjectListing, S3ObjectRead,
        S3ObjectWrite, S3RequestFailure, S3Response,
    };
    use crate::{
        AnswerDefect, EventId, EventStorageBytes, MessageKey, NookFailure, ProtocolViolation,
        ProviderAnswer, ProviderFailureCause, ProviderRequest, S3Request, StatusMeaning,
    };

    const EVENT: &[u8] = b"event: first\n";

    /// A delimited page of a keyring folder, with the `&#34;` quote escapes
    /// Go-based S3 servers write into `ETag`.
    const SERVER_KEYRING_FOLDER: &str = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        "\n",
        r#"<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><Name>nook-dev</Name>"#,
        "<Prefix>e2e-run-1/meta-secret-nook/idn_abcdefghijk/</Prefix><MaxKeys>1000</MaxKeys>",
        "<Delimiter>/</Delimiter><IsTruncated>false</IsTruncated><Contents>",
        "<Key>e2e-run-1/meta-secret-nook/idn_abcdefghijk/identity.yaml</Key>",
        "<ETag>&#34;fb4cdbcd656745d8fd4a22ed9e2680f5&#34;</ETag><Size>16</Size>",
        "<StorageClass>STANDARD</StorageClass><LastModified>2026-10-31T21:27:58Z</LastModified>",
        "</Contents><CommonPrefixes><Prefix>e2e-run-1/meta-secret-nook/idn_abcdefghijk/log/</Prefix>",
        "</CommonPrefixes><CommonPrefixes>",
        "<Prefix>e2e-run-1/meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/</Prefix>",
        "</CommonPrefixes><KeyCount>3</KeyCount></ListBucketResult>",
    );

    /// A truncated page in the shape the S3 API Reference documents.
    const TRUNCATED_PAGE: &str = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/">"#,
        "<Name>bucket</Name><Prefix>p/</Prefix><KeyCount>2</KeyCount><MaxKeys>2</MaxKeys>",
        "<IsTruncated>true</IsTruncated>",
        "<NextContinuationToken>1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=</NextContinuationToken>",
        "<Contents><Key>p/a.yaml</Key><LastModified>2026-10-31T10:00:00.000Z</LastModified>",
        "<ETag>&quot;9b2c&quot;</ETag><Size>412</Size><StorageClass>STANDARD</StorageClass></Contents>",
        "<Contents><Key>p/b.yaml</Key><LastModified>2026-10-31T10:00:01.000Z</LastModified>",
        "<ETag>&quot;0f34&quot;</ETag><Size>398</Size><StorageClass>STANDARD</StorageClass></Contents>",
        "</ListBucketResult>",
    );

    fn answer(status: u16, body: &[u8]) -> anyhow::Result<S3Response> {
        Ok(S3Response {
            status: StatusCode::from_u16(status)?,
            body: Bytes::copy_from_slice(body),
        })
    }

    fn answered(status: u16) -> anyhow::Result<ProviderFailureCause> {
        Ok(ProviderFailureCause::Answered(ProviderAnswer::from(
            StatusCode::from_u16(status)?,
        )))
    }

    #[test]
    fn each_status_means_what_its_request_asked_for() -> anyhow::Result<()> {
        let found = || Ok(S3ObjectRead::Found(EventStorageBytes::from(EVENT.to_vec())));
        let denied = answered(403)?;
        let other = answered;
        // Each row: the status, then what a read, a create-only write, and a
        // deletion make of it. A listing fails like a read, except that its
        // success body must be a listing and a 404 is the provider's.
        for (status, read, write, deletion) in [
            (
                200,
                found(),
                Ok(S3ObjectWrite::Created),
                Ok(S3ObjectDeletion::Deleted),
            ),
            (
                204,
                found(),
                Ok(S3ObjectWrite::Created),
                Ok(S3ObjectDeletion::Deleted),
            ),
            (
                404,
                Ok(S3ObjectRead::Absent),
                Err(answered(404)?),
                Ok(S3ObjectDeletion::Absent),
            ),
            (
                412,
                Err(other(412)?),
                Ok(S3ObjectWrite::AlreadyExists),
                Err(other(412)?),
            ),
            (403, Err(denied), Err(denied), Err(denied)),
        ] {
            assert_eq!(
                S3ObjectRead::try_from(answer(status, EVENT)?)
                    .map_err(|failure| failure.provider_failure(S3Request::ObjectRead).cause),
                read,
                "{status}"
            );
            assert_eq!(
                S3ObjectWrite::try_from(answer(status, EVENT)?)
                    .map_err(|failure| failure.provider_failure(S3Request::ObjectWrite).cause),
                write,
                "{status}"
            );
            assert_eq!(
                S3ObjectDeletion::try_from(answer(status, EVENT)?)
                    .map_err(|failure| failure.provider_failure(S3Request::ObjectDelete).cause),
                deletion,
                "{status}"
            );
        }
        for (status, listing) in [
            (
                200,
                ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
            ),
            (404, answered(404)?),
            (412, other(412)?),
            (403, denied),
        ] {
            assert_eq!(
                S3ObjectListing::try_from(answer(status, EVENT)?)
                    .map_err(|failure| failure.provider_failure(S3Request::ObjectList).cause),
                Err(listing),
                "{status}"
            );
        }
        Ok(())
    }

    #[test]
    fn provider_failures_retain_status_and_meaning_without_response_bodies() -> anyhow::Result<()> {
        // A 403 names the key; any other status shows its operation's message.
        let operation = MessageKey::from(keys::ProviderSetupKey::S3ListFailed);
        for (status, meaning, shown) in [
            (401, StatusMeaning::Unauthorized, operation.clone()),
            (
                403,
                StatusMeaning::Forbidden,
                MessageKey::from(keys::ErrorsKey::S3KeyAccessDenied),
            ),
            (429, StatusMeaning::RateLimited, operation.clone()),
            (500, StatusMeaning::ServerError, operation.clone()),
            (503, StatusMeaning::ServerError, operation.clone()),
            (301, StatusMeaning::Redirection, operation.clone()),
            (400, StatusMeaning::ClientError, operation.clone()),
        ] {
            let body = b"<Error><Message>No key team/meta-secret-nook/x</Message></Error>";
            let Err(failure) = S3ObjectListing::try_from(answer(status, body)?) else {
                anyhow::bail!("listing accepted an error status");
            };
            let Err(read) = S3ObjectRead::try_from(answer(status, body)?) else {
                anyhow::bail!("read accepted an error status");
            };
            assert_eq!(
                read.provider_failure(S3Request::ObjectRead).cause,
                answered(status)?
            );
            assert_eq!(
                failure.provider_failure(S3Request::ObjectList).cause,
                answered(status)?
            );
            assert_eq!(
                failure.to_string(),
                format!("S3 request failed with status {status}")
            );
            let provider = failure.provider_failure(S3Request::ObjectList);
            assert_eq!(
                provider.cause,
                ProviderFailureCause::Answered(ProviderAnswer::from(StatusCode::from_u16(status)?))
            );
            let ProviderFailureCause::Answered(answer) = provider.cause else {
                anyhow::bail!("expected an answered failure for {status}");
            };
            assert_eq!(StatusMeaning::from(answer), meaning, "{status}");
            let report = NookFailure::Provider(provider).report(operation.clone());
            assert_eq!(report.message_key, shown, "{status}");
        }
        Ok(())
    }

    #[test]
    fn protocol_failures_keep_their_violation_without_the_event() -> anyhow::Result<()> {
        let event_id = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        for (failure, cause) in [
            (
                S3RequestFailure::HeadTimeout,
                ProviderFailureCause::Protocol(ProtocolViolation::ManifestHeadTimeout),
            ),
            (
                S3RequestFailure::ManifestRollback,
                ProviderFailureCause::Protocol(ProtocolViolation::ManifestRollback),
            ),
            (
                S3RequestFailure::ManifestConflict,
                ProviderFailureCause::Protocol(ProtocolViolation::ManifestConflict),
            ),
            (
                S3RequestFailure::MalformedResponse,
                ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape),
            ),
            (
                S3RequestFailure::EventContentDiverged {
                    event_id: event_id.clone(),
                },
                ProviderFailureCause::Protocol(ProtocolViolation::EventContentDiverged),
            ),
            (
                S3RequestFailure::EventConflictUnresolved { event_id },
                ProviderFailureCause::Protocol(ProtocolViolation::EventConflictUnresolved),
            ),
        ] {
            let provider = failure.provider_failure(S3Request::SegmentWrite);
            assert_eq!(
                provider.request,
                ProviderRequest::S3(S3Request::SegmentWrite)
            );
            assert_eq!(provider.cause, cause);
        }
        Ok(())
    }

    #[test]
    fn a_listing_page_reads_its_keys_folders_and_continuation() -> anyhow::Result<()> {
        let page = S3ObjectListing::try_from(answer(200, SERVER_KEYRING_FOLDER.as_bytes())?)?;
        assert_eq!(
            page.keys,
            vec!["e2e-run-1/meta-secret-nook/idn_abcdefghijk/identity.yaml"]
        );
        assert_eq!(
            page.folders,
            vec![
                "e2e-run-1/meta-secret-nook/idn_abcdefghijk/log/",
                "e2e-run-1/meta-secret-nook/idn_abcdefghijk/store_abcdefghijk/",
            ]
        );
        assert_eq!(page.continuation, S3ListingContinuation::Complete);

        // The namespace declaration is optional.
        let plain =
            TRUNCATED_PAGE.replace(r#" xmlns="http://s3.amazonaws.com/doc/2006-03-01/""#, "");
        for truncated in [TRUNCATED_PAGE, plain.as_str()] {
            let page = S3ObjectListing::try_from(answer(200, truncated.as_bytes())?)?;
            assert_eq!(page.keys, vec!["p/a.yaml", "p/b.yaml"]);
            assert!(page.folders.is_empty());
            assert_eq!(
                page.continuation,
                S3ListingContinuation::Continues(
                    "1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=".to_owned()
                )
            );
        }

        // The token may come before the truncation flag; a complete page
        // ignores a token it carries.
        for (body, continuation) in [
            (
                "<ListBucketResult><NextContinuationToken>t</NextContinuationToken>\
                 <IsTruncated>true</IsTruncated></ListBucketResult>",
                S3ListingContinuation::Continues("t".to_owned()),
            ),
            (
                "<ListBucketResult><IsTruncated>false</IsTruncated>\
                 <NextContinuationToken>t</NextContinuationToken></ListBucketResult>",
                S3ListingContinuation::Complete,
            ),
        ] {
            let page = S3ObjectListing::try_from(answer(200, body.as_bytes())?)?;
            assert_eq!(page.continuation, continuation, "{body}");
            assert!(page.keys.is_empty() && page.folders.is_empty());
        }

        let no_token = TRUNCATED_PAGE.replace(
            "<NextContinuationToken>1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=</NextContinuationToken>",
            "",
        );
        let empty_token = TRUNCATED_PAGE.replace(
            "1ueGcxLPRx1Tr/XYExHnhbYLgveDs2J/wm36Hy4vbOwM=</NextContinuationToken>",
            "</NextContinuationToken>",
        );
        for body in [
            no_token.as_bytes(),
            empty_token.as_bytes(),
            b"",
            b"not xml",
            b"<ListBucketResult><IsTruncated>private-token</IsTruncated></ListBucketResult>",
            b"<ListBucketResult/>",
            b"<ListBucketResult><Name>bucket</Name></ListBucketResult>",
            b"<ListBucketResult><IsTruncated>true</IsTruncated><IsTruncated>false</IsTruncated></ListBucketResult>",
            b"<ListBucketResult><IsTruncated>true</IsTruncated><NextContinuationToken>a</NextContinuationToken><NextContinuationToken>b</NextContinuationToken></ListBucketResult>",
        ] {
            let Err(failure) = S3ObjectListing::try_from(answer(200, body)?) else {
                anyhow::bail!("malformed listing was accepted");
            };
            assert!(!format!("{failure:?}").contains("private-token"));
            assert_eq!(failure.provider_failure(S3Request::ObjectList).cause,
                ProviderFailureCause::MalformedAnswer(AnswerDefect::UnexpectedShape));
            assert!(matches!(failure, S3RequestFailure::MalformedResponse | S3RequestFailure::Listing(_)));
        }
        // A body that is not text says so, whatever it would have parsed as.
        for body in [
            &[0xff, 0xfe, 0x00][..],
            b"<ListBucketResult><IsTruncated>false</IsTruncated>\xff</ListBucketResult>",
        ] {
            let Err(failure @ S3RequestFailure::NotUtf8Response(_)) =
                S3ObjectListing::try_from(answer(200, body)?)
            else {
                anyhow::bail!("invalid listing bytes did not produce a UTF-8 failure");
            };
            let Some(source) = failure.source() else {
                anyhow::bail!("missing listing text error");
            };
            assert!(source.is::<Utf8Error>());
            assert_eq!(
                failure.provider_failure(S3Request::ObjectList).cause,
                ProviderFailureCause::MalformedAnswer(AnswerDefect::NotUtf8)
            );
        }
        Ok(())
    }

    #[test]
    fn a_taken_event_key_is_settled_like_an_existing_event_file() -> anyhow::Result<()> {
        let event_id = EventId::parse(&format!("sha256u:{}", "A".repeat(43)))?;
        let requested = EventStorageBytes::from(EVENT.to_vec());
        let existing = S3ExistingEvent {
            event_id: &event_id,
            requested: &requested,
        };
        existing.settle(S3ObjectRead::Found(requested.clone()))?;
        assert!(matches!(
            existing.settle(S3ObjectRead::Found(EventStorageBytes::from(
                b"event: other\n".to_vec()
            ))),
            Err(S3RequestFailure::EventContentDiverged { event_id: id }) if id == event_id
        ));
        assert!(matches!(
            existing.settle(S3ObjectRead::Absent),
            Err(S3RequestFailure::EventConflictUnresolved { event_id: id }) if id == event_id
        ));
        Ok(())
    }
}
