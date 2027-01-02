#![cfg_attr(dylint_lib = "nook_domain_api", deny(unowned_function))]
#![cfg_attr(
    dylint_lib = "nook_domain_api",
    forbid(invalid_unowned_function_suppression)
)]
//! Proton’s `WebClients` module `packages/pass/lib/crypto/utils/export.ts` emits one
//! armored message encrypted with an iterated and salted password.
use super::{
    ProtonPassExport, ProtonPassImportError as Error, ProtonPassImportInput, ProtonPassImportPlan,
};
use crate::secrets::import_support::archive::ArchiveEntry;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use nook_auth2::Base64Failure;
use std::{cmp::Ordering, str};
use zeroize::Zeroizing;

/// A binary message admitted by the export packet parser.
#[cfg_attr(test, derive(PartialEq, Eq))]
pub struct ProtonPassMessage<'a>(&'a [u8]);

impl<'a> ProtonPassMessage<'a> {
    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: exposes admitted OpenPGP packets to the decryption adapter"
        )
    )]
    #[must_use]
    pub fn as_bytes(&self) -> &'a [u8] {
        self.0
    }
}

/// An adapter's transient plaintext. Core still checks its size and parses the JSON.
#[derive(derive_more::From)]
pub struct ProtonPassPlaintext(Zeroizing<Vec<u8>>);

/// Cryptographic boundary for an admitted binary `OpenPGP` message. Implementors
/// must authenticate the entire payload and return only verified literal data.
pub trait ProtonPassDecryptor {
    fn decrypt(
        &self,
        encrypted: ProtonPassMessage<'_>,
        password: &str,
    ) -> impl Future<Output = Result<ProtonPassPlaintext, Error>>;
}

pub(in crate::secrets) struct ArmoredProtonExport<'source, 'password> {
    pub(in crate::secrets) armor: &'source [u8],
    pub(in crate::secrets) password: &'password str,
}

pub(in crate::secrets) enum PreparedExport<'a> {
    Plain(ProtonPassImportPlan),
    Encrypted(AdmittedProtonPackets<'a>),
}

/// A password checked against the import policy travels with its original packets.
/// Only the armor decoder can create this state.
pub(in crate::secrets) struct AdmittedProtonPackets<'a> {
    bytes: Zeroizing<Vec<u8>>,
    password: &'a str,
}

impl PreparedExport<'_> {
    const MAX_PACKET_BYTES: usize = 65 * 1024 * 1024;
    pub(in crate::secrets) const HEADER: &'static [u8] = b"-----BEGIN PGP MESSAGE-----";

    pub(in crate::secrets) fn plain(json: &str) -> Result<Self, Error> {
        ProtonPassImportInput::check_file_size(json.len())?;
        ProtonPassExport::try_from(json)
            .map(ProtonPassExport::plan)
            .map(Self::Plain)
            .map_err(Error::from)
    }
}

impl<'a> TryFrom<ArmoredProtonExport<'_, 'a>> for PreparedExport<'a> {
    type Error = Error;
    fn try_from(export: ArmoredProtonExport<'_, 'a>) -> Result<Self, Error> {
        let ArmoredProtonExport { armor, password } = export;
        ProtonPassImportInput::check_file_size(armor.len())?;
        match password.len() {
            0 => return Err(Error::EncryptedExport),
            1..=4096 => (),
            _ => return Err(Error::InvalidPassword),
        }
        let armored = str::from_utf8(armor).map_err(Error::ArmorText)?;
        let mut lines = armored.trim_ascii_end().lines();
        if lines.next().map(str::as_bytes) != Some(Self::HEADER)
            || lines.next_back() != Some("-----END PGP MESSAGE-----")
        {
            return Err(Error::UnsupportedEncryption);
        }
        let mut header_size = 0;
        loop {
            let line = lines.next().ok_or(Error::UnsupportedEncryption)?;
            if line.is_empty() {
                break;
            }
            header_size += line.len();
            if header_size > 8192 || !line.contains(": ") {
                return Err(Error::UnsupportedEncryption);
            }
        }
        // RFC 9580 makes the optional armor checksum informational. The
        // encrypted message's MDC is mandatory and verified by the adapter.
        if let Some(checksum) = lines.clone().next_back().and_then(|l| l.strip_prefix('=')) {
            if checksum.len() != 4
                || STANDARD
                    .decode(checksum)
                    .map_err(Base64Failure::from)?
                    .len()
                    != 3
            {
                return Err(Error::UnsupportedEncryption);
            }
            lines.next_back();
        }
        let mut encoded = Zeroizing::new(String::new());
        for line in lines {
            if line.is_empty() || line.len() > 128 {
                return Err(Error::UnsupportedEncryption);
            }
            if encoded.len() + line.len() > (Self::MAX_PACKET_BYTES + 54).div_ceil(3) * 4 {
                return Err(Error::ExportTooLarge);
            }
            encoded.push_str(line);
        }
        let bytes = Zeroizing::new(
            STANDARD
                .decode(encoded.as_bytes())
                .map_err(Base64Failure::from)?,
        );
        Self::check_packets(&bytes)?;
        Ok(Self::Encrypted(AdmittedProtonPackets { bytes, password }))
    }
}

impl PreparedExport<'_> {
    // Only Proton's OpenPGP.js profile. Reject public-key, legacy SED, multiple
    // password packets and attacker-selected KDF parameters before decryption.
    fn check_packets(bytes: &[u8]) -> Result<(), Error> {
        // New-format SKESK, length 46: v4, AES-256, iterated salted SHA-256,
        // eight salt bytes, encoded count 255, 33 wrapped session-key bytes.
        let [0xc3, 46, 4, 9, 3, 8, rest @ ..] = bytes else {
            return Err(Error::UnsupportedEncryption);
        };
        let Some([255, wrapped @ ..]) = rest.get(8..) else {
            return Err(Error::UnsupportedEncryption);
        };
        let Some([0xd2, body @ ..]) = wrapped.get(33..) else {
            return Err(Error::UnsupportedEncryption);
        };
        // RFC 9580 section 4.2.1 definite lengths. Proton encrypts an in-memory
        // byte array, so partial packets and trailing messages are unnecessary.
        let (length, body) = match body {
            [a @ 0..=191, rest @ ..] => (usize::from(*a), rest),
            [a @ 192..=223, b, rest @ ..] => {
                ((usize::from(*a) - 192) * 256 + usize::from(*b) + 192, rest)
            }
            [255, a, b, c, d, rest @ ..] => {
                (usize::try_from(u32::from_be_bytes([*a, *b, *c, *d]))?, rest)
            }
            _ => return Err(Error::UnsupportedEncryption),
        };
        if length > Self::MAX_PACKET_BYTES {
            return Err(Error::ExportTooLarge);
        }
        if length != body.len() || length < 42 || body.first() != Some(&1) {
            return Err(Error::UnsupportedEncryption);
        }
        Ok(())
    }

    pub(super) async fn plan(
        self,
        crypto: &impl ProtonPassDecryptor,
    ) -> Result<ProtonPassImportPlan, Error> {
        match self {
            Self::Plain(plan) => Ok(plan),
            Self::Encrypted(packets) => packets.decrypt(crypto).await?.plan(),
        }
    }
}
impl AdmittedProtonPackets<'_> {
    async fn decrypt(
        self,
        crypto: &impl ProtonPassDecryptor,
    ) -> Result<ProtonPassPlaintext, Error> {
        let Self { bytes, password } = self;
        crypto
            .decrypt(ProtonPassMessage(&bytes), password)
            .await
            .map_err(|error| Error::Decryption(Box::new(error)))
    }
}
impl ProtonPassPlaintext {
    fn plan(self) -> Result<ProtonPassImportPlan, Error> {
        let Self(json) = self;
        if let Ordering::Greater =
            u64::try_from(json.len())?.cmp(&ArchiveEntry::MAX_EXPORT_DATA_BYTES)
        {
            return Err(Error::ExportTooLarge);
        }
        let text = str::from_utf8(&json).map_err(Error::Plaintext)?;
        ProtonPassExport::try_from(text)
            .map(ProtonPassExport::plan)
            .map_err(Error::DecryptedData)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ProtonPassImportInput, tests::ProtonPassZipFixture};
    use super::{
        AdmittedProtonPackets, ArmoredProtonExport, Error, PreparedExport, ProtonPassDecryptor,
        ProtonPassMessage, ProtonPassPlaintext,
    };
    use crate::SecretValue;
    use anyhow::Context as _;
    use std::{
        cell::Cell,
        future::ready,
        pin::pin,
        task::{Context, Poll, Waker},
    };
    use zeroize::Zeroizing;

    // Independent OpenPGP.js output using Proton's binary export options.
    const SYNTHETIC: &[u8] = include_bytes!("../fixtures/proton_encrypted_synthetic.pgp");
    const PASSWORD: &str = "nook-synthetic";

    #[derive(Default)]
    struct CryptoProbe(Cell<usize>);

    #[derive(PartialEq, Eq)]
    struct ProbeRequest<'a> {
        encrypted: ProtonPassMessage<'a>,
        password: &'a str,
    }

    impl AdmittedProtonPackets<'_> {
        fn check_probe(&self, request: ProbeRequest<'_>) -> Result<ProtonPassPlaintext, Error> {
            let expected = ProbeRequest {
                encrypted: ProtonPassMessage(&self.bytes),
                password: self.password,
            };
            match request {
                observed if observed == expected => Ok(ProtonPassPlaintext::from(Zeroizing::new(
                    ProtonPassZipFixture::export_json().as_bytes().to_vec(),
                ))),
                _ => Err(Error::InvalidPassword),
            }
        }
    }

    impl ProtonPassDecryptor for CryptoProbe {
        fn decrypt(
            &self,
            encrypted: ProtonPassMessage<'_>,
            password: &str,
        ) -> impl Future<Output = Result<ProtonPassPlaintext, Error>> {
            ready(self.authenticate(ProbeRequest {
                encrypted,
                password,
            }))
        }
    }
    impl CryptoProbe {
        fn authenticate(&self, request: ProbeRequest<'_>) -> Result<ProtonPassPlaintext, Error> {
            self.0.set(self.0.get() + 1);
            let PreparedExport::Encrypted(expected) =
                PreparedExport::try_from(ArmoredProtonExport {
                    armor: SYNTHETIC,
                    password: PASSWORD,
                })?
            else {
                return Err(Error::InvalidPassword);
            };
            expected.check_probe(request)
        }
        fn import(
            &self,
            bytes: &[u8],
            password: &str,
        ) -> Result<super::ProtonPassImportPlan, Error> {
            let mut task =
                pin!(ProtonPassImportInput::from(bytes).plan_with_password(password, self));
            match task.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(plan) => plan,
                Poll::Pending => panic!("the synchronous test adapter cannot suspend"),
            }
        }
    }

    #[test]
    fn encrypted_zip_and_standalone_armor_use_identical_packets_once_per_attempt()
    -> anyhow::Result<()> {
        let archive = ProtonPassZipFixture {
            name: "Proton Pass/data.pgp",
            data: SYNTHETIC,
        }
        .build()?;
        for bytes in [archive.as_slice(), SYNTHETIC] {
            let probe = CryptoProbe::default();
            assert!(matches!(
                probe.import(bytes, ""),
                Err(Error::EncryptedExport)
            ));
            assert_eq!(probe.0.get(), 0);
            assert!(matches!(
                probe.import(bytes, "incorrect"),
                Err(Error::Decryption(source)) if matches!(*source, Error::InvalidPassword)
            ));
            assert_eq!(probe.0.get(), 1);
            let plan = probe.import(bytes, PASSWORD)?;
            assert_eq!(probe.0.get(), 2);
            assert!(matches!(plan.items.first(), Some(SecretValue::Login(_))));
        }
        Ok(())
    }

    #[test]
    fn only_single_authenticated_proton_profile_is_admitted() -> anyhow::Result<()> {
        let PreparedExport::Encrypted(super::AdmittedProtonPackets { bytes, .. }) =
            PreparedExport::try_from(ArmoredProtonExport {
                armor: SYNTHETIC,
                password: PASSWORD,
            })?
        else {
            anyhow::bail!("expected the encrypted fixture");
        };
        // Reject unbounded Argon2, a changed iteration count, a second SKESK,
        // unauthenticated SED, and an unsupported SEIPD version.
        for (offset, value) in [(4, 4), (14, 1), (48, 0xc3), (48, 0xc9), (51, 2)] {
            let mut changed = bytes.to_vec();
            *changed.get_mut(offset).context("short fixture")? = value;
            assert!(matches!(
                PreparedExport::check_packets(&changed),
                Err(Error::UnsupportedEncryption)
            ));
        }
        let mut extra = bytes.to_vec();
        extra.push(0);
        assert!(PreparedExport::check_packets(&extra).is_err());
        assert!(PreparedExport::check_packets(bytes.get(..52).context("short fixture")?).is_err());
        Ok(())
    }

    #[test]
    fn invalid_armor_or_disguised_plaintext_never_reaches_the_adapter() -> anyhow::Result<()> {
        let probe = CryptoProbe::default();
        let joined = [SYNTHETIC, SYNTHETIC].concat();
        let archive = ProtonPassZipFixture {
            name: "data.pgp",
            data: br#"{"vaults":{}}"#,
        }
        .build()?;
        for bytes in [
            joined.as_slice(),
            archive.as_slice(),
            b"-----BEGIN PGP MESSAGE-----\n\nAAAA",
        ] {
            assert!(matches!(
                probe.import(bytes, PASSWORD),
                Err(Error::UnsupportedEncryption)
            ));
        }
        assert_eq!(probe.0.get(), 0);
        Ok(())
    }
}
