//! Compiler, declaration and codec failures discovered while tracing persisted types.
use std::{path::PathBuf, sync::Arc};

use nook_app_common::{ObjectId, ObjectVersion};
use thiserror::Error;

use super::keyring::KeyringMember;
use super::{KeyringRename, ProtectionParameter, VersionMember};
use crate::custom::CodecError;

#[derive(Debug, Error)]
pub enum ObjectIdError {
    #[error("expected an ObjectId:: declaration")]
    Unqualified,
    #[error("unknown ObjectId variant")]
    Variant(#[from] strum::ParseError),
}

#[derive(Debug, Error)]
pub enum KeyringNameError {
    #[error("missing keyring member")]
    MissingMember,
    #[error("missing Serde name")]
    MissingName,
    #[error("expected exactly one Serde rename attribute")]
    InvalidAttribute,
    #[error("unknown Serde rename")]
    Unknown(#[from] strum::ParseError),
    #[error("different published Serde rename")]
    Mismatch,
}

#[derive(Debug, Error)]
pub enum DiscoveryError {
    #[cfg(test)]
    #[error("missing fixture directory")]
    MissingFixtureDirectory,
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Syntax(#[from] syn::Error),
    #[error("{path}: {source}")]
    ReadSource {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path}:{line}: {source}")]
    Revision {
        path: PathBuf,
        line: std::num::NonZeroUsize,
        source: Arc<Self>,
    },
    #[error("expected const VERSION: ObjectVersion = ObjectVersion::new(positive decimal literal)")]
    VersionSyntax(#[source] syn::Error),
    #[error("expected const VERSION: ObjectVersion = ObjectVersion::new(positive decimal literal)")]
    VersionNumber(#[source] std::num::ParseIntError),
    #[error("expected const VERSION: ObjectVersion = ObjectVersion::new(positive decimal literal)")]
    ZeroVersion(#[source] std::num::TryFromIntError),
    #[error("{path}: {source}")]
    Document { path: PathBuf, source: Arc<Self> },
    #[error("{path}: {source}")]
    Shape { path: String, source: Arc<Self> },
    #[error("{path}: {source}")]
    Codec { path: String, source: CodecError },
    #[error("Serde descriptor for {name}: {source}")]
    SerdeDescriptor { name: String, source: syn::Error },
    #[error("custom Serde field codec {owner} {hook} requires an explicit wire adapter")]
    UnsupportedHook { owner: String, hook: String },
    #[error("compiler inventory command {command} failed: {stderr}")]
    Compiler { command: String, stderr: String },
    #[error("ambiguous local library target {name}")]
    AmbiguousTarget { name: String },
    #[error("duplicate family ID {id:?}")]
    DuplicateFamilyId { id: ObjectId },
    #[error("native and WebAssembly contracts disagree for {rust_type}")]
    TargetMismatch { rust_type: String },
    #[error("expected Serde wire type literal")]
    ExpectedWireLiteral,
    #[error("expected Serde wire type name")]
    ExpectedWireName,
    #[error("expected one ObjectVersion field")]
    ObjectVersionFieldCount,
    #[error("missing signed checkpoint declaration")]
    MissingSignedDeclaration,
    #[error("signed checkpoint scalar cannot be a projection variant")]
    SignedDeclarationTag,
    #[error("unexpected ObjectVersion arguments")]
    ObjectVersionArguments,
    #[error("unsupported compiler reference inside durable type")]
    UnsupportedCompilerReference,
    #[error("unknown rustdoc field shape")]
    UnknownFieldShape,
    #[error("incomplete private field inventory")]
    IncompleteFields,
    #[error("expected rustdoc field")]
    ExpectedField,
    #[error("incomplete private enum inventory")]
    IncompleteVariants,
    #[error("VERSION must use nook_app_common::ObjectVersion")]
    VersionType,
    #[error("expected format 61 rustdoc JSON with private items")]
    RustdocFormat,
    #[error("missing rustdoc index")]
    MissingIndex,
    // Retain the required path diagnostic while distinguishing an absent ID
    // from an invalid list in a present path entry.
    #[error("expected compiler list")]
    UnlistedRustdocPath,
    #[error("expected compiler list")]
    ExpectedList,
    #[error("expected compiler string")]
    ExpectedString,
    #[error("expected a single identity_directory_v1 member signing key")]
    DirectorySigningKey,
    #[error("missing GitHub checkpoint variant")]
    MissingCheckpoint,
    #[error("unexpected GitHub checkpoint discriminator")]
    CheckpointDiscriminator,
    #[error("expected a single protection parameter value")]
    ParameterCount,
    #[error("expected a unit protection parameter")]
    ParameterShape,
    #[error("expected protection record fields")]
    MissingProtectionFields,
    #[error("unexpected protection discriminator layout")]
    ProtectionDiscriminator,
    #[error("the released protection fields changed")]
    ProtectionFieldsChanged,
    #[error("unknown field style")]
    FieldStyle,
    #[error("expected a literal Serde codec path")]
    ExpectedCodecLiteral,
    #[error("expected a string Serde codec path")]
    ExpectedCodecPath,
    #[error("VERSION span outside its Versioned impl")]
    VersionOutsideImpl,
    #[error("VERSION line outside source")]
    VersionLine,
    #[error("VERSION column outside source")]
    VersionColumn,
    #[error("invalid VERSION span")]
    VersionSpan,
    #[error("missing live payload")]
    MissingLivePayload,
    #[error("expected const VERSION: ObjectVersion = ObjectVersion::new(positive decimal literal)")]
    VersionExpression,
    #[error("manifest has no parent")]
    ManifestParent,
    #[error("missing rustc host triple")]
    HostTriple,
    #[error("missing current payload for {family}")]
    MissingCurrentPayload { family: String },
    #[error("no compiler descriptor for {path}")]
    MissingDescriptor { path: String },
    #[error("unregistered durable enum {path} in payload {start}")]
    UnregisteredPayloadEnum { path: String, start: String },
    #[error("durable type {start} reaches projected alias {path}; store the family enum")]
    ProjectedAlias { start: String, path: String },
    #[error(
        "unregistered durable enum {path} reachable from {family} via {start}: implement Versioned and list it in its owning crate"
    )]
    UnregisteredDurableEnum {
        path: String,
        family: String,
        start: String,
    },
    #[error("expected Versioned struct or enum at {path}")]
    PayloadKind { path: String },
    #[error("handwritten Serde implementation for {dependency} requires an explicit wire adapter")]
    MissingAdapter { dependency: String },
    #[error("missing payload {member}")]
    MissingPayload { member: String },
    #[error("expected one local root package {root}")]
    RootPackage { root: String },
    #[error("missing Cargo node {id}")]
    MissingNode { id: String },
    #[error("missing Cargo package {id}")]
    MissingPackage { id: String },
    #[error(
        "unresolved Serde {operation} wire type {name} in {owner}; require a compiler-resolved conversion"
    )]
    UnresolvedConversion {
        operation: String,
        name: String,
        owner: String,
    },
    #[error("expected a known ObjectId variant, got {value}")]
    UnknownObjectId {
        value: String,
        source: ObjectIdError,
    },
    #[error("expected transparent NonZeroU32 ObjectVersion, found {definition}")]
    ObjectVersionShape { definition: String },
    #[error("missing family {path}")]
    MissingFamily { path: String },
    #[error("expected a named version family at {name}")]
    FamilyName { name: String },
    #[error("expected a version enum at {name}")]
    FamilyKind { name: String },
    #[error("expected one payload per variant of {name}")]
    PayloadCount { name: String },
    #[error("unregistered payload {payload} in {name}")]
    UnregisteredPayload { payload: String, name: String },
    #[error("duplicate revision {version} in {name}")]
    DuplicateRevision {
        version: ObjectVersion,
        name: String,
    },
    #[error("invalid revision {version} for {payload} in {name}")]
    InvalidRevision {
        version: ObjectVersion,
        payload: String,
        name: String,
    },
    #[error("{name} must select its highest revision as Current")]
    OutdatedCurrent { name: String },
    #[error("missing advance implementation for {name}")]
    MissingAdvance { name: String },
    #[error("missing adjacent From<{from}> for {to}")]
    MissingUpgrade { from: String, to: String },
    #[error("unexpected current name {latest}")]
    CurrentName { latest: String },
    #[error("duplicate family {name} for {other}")]
    ConflictingFamily { name: String, other: String },
    #[error("non-adjacent or foreign conversion From<{from}> for {to}")]
    ForeignConversion { from: String, to: String },
    #[error("no family owns {path}")]
    UnownedPayload { path: String },
    #[error("expected concrete family {path}")]
    GenericFamily { path: String },
    #[error("missing private rustdoc item {id}")]
    MissingRustdocItem { id: String },
    #[error("generic implementation needs a concrete descriptor: {owner}")]
    GenericImplementation { owner: String },
    #[error("missing {name} on {owner}")]
    MissingMember { name: VersionMember, owner: String },
    #[error("{owner} must derive CURRENT from its Current payload")]
    ExplicitCurrentVersion { owner: String },
    #[error("expected a concrete Current on {owner}")]
    GenericCurrent { owner: String },
    #[error("duplicate family {owner}")]
    DuplicateFamily { owner: String },
    #[error("duplicate Versioned implementation for {owner}")]
    DuplicateImplementation { owner: String },
    #[error("ambiguous Rust type path {path}")]
    AmbiguousPath { path: String },
    #[error("{owner}::{} must retain its exact published Serde name {rename}", KeyringMember::from(.rename))]
    KeyringRename {
        owner: String,
        rename: KeyringRename,
        source: KeyringNameError,
    },
    #[error("no payload {owner}")]
    MissingParentPayload { owner: String },
    #[error("no payload {child}")]
    MissingChildPayload { child: String },
    #[error("{owner} directly embeds {child}; use the registered child family enum")]
    UntaggedChild { owner: String, child: String },
    #[error("family {name} requires derived Serialize and Deserialize with {contract}")]
    FamilyCodec {
        name: String,
        contract: &'static str,
    },
    #[error("unexpected nested codec on {name}")]
    NestedCodec { name: String },
    #[error("unexpected released codec for {path}")]
    ReleasedCodec { path: String },
    #[error("unexpected released codec for {path}")]
    ReleasedShape { path: String, source: Arc<Self> },
    #[error("missing released type {path}")]
    MissingReleasedKey { path: &'static str },
    #[error("missing released record {path}")]
    MissingReleasedRecord { path: String },
    #[error("missing protection field {parameter}")]
    MissingProtectionField { parameter: ProtectionParameter },
    #[error("expected protection field of type {parameter}")]
    ProtectionFieldType { parameter: ProtectionParameter },
    #[error("missing Serde descriptor for {name}")]
    MissingSerdeDescriptor { name: String },
}
