//! Admission of the public KDBX 4 envelope before a password is used.
//! The keepass reader still verifies the header and every payload HMAC.
//! Wire reference: <https://keepass.info/help/kb/kdbx_4.html>
use super::{Database, DatabaseKey, ErrorKind, PasswordManagerImportPlan, database::Entries};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

const MIB: usize = 1024 * 1024;
pub(super) const MAX_FILE: usize = 16 * MIB;
// The upstream gzip reader doesn't expose an output limit. A DEFLATE
// length/distance pair costs at least two bits and emits at most 258
// bytes (1032:1). Bounding the entire file bounds inflation below 65 MiB.
const MAX_COMPRESSED_FILE: usize = 64 * 1024;

struct Fields<'a>(&'a [u8]);
impl<'a> Fields<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ErrorKind> {
        let (head, tail) = self.0.split_at_checked(n).ok_or(ErrorKind::Invalid)?;
        self.0 = tail;
        Ok(head)
    }
    fn byte(&mut self) -> Result<u8, ErrorKind> {
        let (head, tail) = self.0.split_first().ok_or(ErrorKind::Invalid)?;
        self.0 = tail;
        Ok(*head)
    }
    fn sized(&mut self) -> Result<&'a [u8], ErrorKind> {
        let size = u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| ErrorKind::Invalid)?);
        self.take(size as usize)
    }
    fn blocks(mut self) -> Result<(), ErrorKind> {
        self.take(64)?; // Header digest and HMAC
        for _ in 0..=4096 {
            self.take(32)?;
            if self.sized()?.is_empty() {
                return if self.0.is_empty() {
                    Ok(())
                } else {
                    Err(ErrorKind::Invalid)
                };
            }
        }
        Err(ErrorKind::TooLarge)
    }
}

struct Parameters<'a>(BTreeMap<&'a [u8], &'a [u8]>);
impl<'a> Parameters<'a> {
    fn admit(bytes: &'a [u8]) -> Result<(), ErrorKind> {
        let mut fields = Fields(bytes);
        if fields.take(2)? != [0, 1] {
            return Err(ErrorKind::Unsupported);
        }
        let mut params = Self(BTreeMap::new());
        loop {
            let kind = fields.byte()?;
            if kind == 0 {
                break;
            }
            let key = fields.sized()?;
            let value = fields.sized()?;
            match (key, kind, value.len()) {
                (b"$UUID", 0x42, 16)
                | (b"S", 0x42, 8..=64)
                | (b"P" | b"V", 4, 4)
                | (b"M" | b"R" | b"I", 5, 8) => (),
                _ => return Err(ErrorKind::Unsupported),
            }
            if params.0.insert(key, value).is_some() {
                return Err(ErrorKind::Invalid);
            }
        }
        if !fields.0.is_empty() {
            return Err(ErrorKind::Invalid);
        }
        let salt = params.value(b"S")?;
        match hex::encode(params.value(b"$UUID")?).as_str() {
            "c9d9f39a628a4460bf740d08c18a4fea" | "7c02bb8279a74ac0927d114a00648238" => {
                if salt.len() != 32 {
                    return Err(ErrorKind::Invalid);
                }
                if !(1..=10_000_000).contains(&params.large(b"R")?) {
                    return Err(ErrorKind::CostTooHigh);
                }
            }
            "ef636ddf8c29444b91f7a9a403e30a0c" | "9e298b1956db4773b23dfc3ec6f0a1e6" => {
                let memory = params.large(b"M")?;
                let iterations = params.large(b"I")?;
                let parallelism = params.small(b"P")?;
                if !matches!(params.small(b"V")?, 0x10 | 0x13) {
                    return Err(ErrorKind::Unsupported);
                }
                if !(1..=16).contains(&parallelism)
                    || !(8192 * u64::from(parallelism)..=128 * 1024 * 1024).contains(&memory)
                    || !memory.is_multiple_of(1024)
                    || !(1..=64).contains(&iterations)
                    || memory * iterations > 1024 * 1024 * 1024
                {
                    return Err(ErrorKind::CostTooHigh);
                }
            }
            _ => return Err(ErrorKind::Unsupported),
        }
        Ok(())
    }
    fn value(&self, key: &[u8]) -> Result<&[u8], ErrorKind> {
        self.0.get(key).copied().ok_or(ErrorKind::Invalid)
    }
    fn large(&self, key: &[u8]) -> Result<u64, ErrorKind> {
        Ok(u64::from_le_bytes(
            self.value(key)?
                .try_into()
                .map_err(|_| ErrorKind::Invalid)?,
        ))
    }
    fn small(&self, key: &[u8]) -> Result<u32, ErrorKind> {
        Ok(u32::from_le_bytes(
            self.value(key)?
                .try_into()
                .map_err(|_| ErrorKind::Invalid)?,
        ))
    }
}

pub(super) struct AdmittedDatabase<'a>(&'a [u8]);
impl<'a> TryFrom<&'a [u8]> for AdmittedDatabase<'a> {
    type Error = ErrorKind;
    fn try_from(bytes: &'a [u8]) -> Result<Self, ErrorKind> {
        if bytes.len() > MAX_FILE {
            return Err(ErrorKind::TooLarge);
        }
        let mut fields = Fields(bytes);
        if fields.take(8)? != [3, 217, 162, 154, 103, 251, 75, 181]
            || !matches!(fields.take(4)?, [0 | 1, 0, 4, 0])
        {
            return Err(ErrorKind::Unsupported);
        }
        let mut header = BTreeMap::new();
        loop {
            let id = fields.byte()?;
            let value = fields.sized()?;
            if bytes.len() - fields.0.len() > 64 * 1024 {
                return Err(ErrorKind::TooLarge);
            }
            if id == 0 {
                break;
            }
            if header.insert(id, value).is_some() {
                return Err(ErrorKind::Invalid);
            }
            match (id, value.len()) {
                (1, _) | (2, 16) | (4, 32) | (7, 12 | 16) => (),
                (3, 4) => match value {
                    [1, 0, 0, 0] if bytes.len() > MAX_COMPRESSED_FILE => {
                        return Err(ErrorKind::TooLarge);
                    }
                    [0 | 1, 0, 0, 0] => (),
                    _ => return Err(ErrorKind::Unsupported),
                },
                (11, _) => Parameters::admit(value)?,
                _ => return Err(ErrorKind::Unsupported),
            }
        }
        let cipher = header.get(&2).ok_or(ErrorKind::Invalid)?;
        let iv = header.get(&7).ok_or(ErrorKind::Invalid)?;
        match (hex::encode(cipher).as_str(), iv.len()) {
            ("31c1f2e6bf714350be5805216afc5aff" | "ad68f29f576f4bb9a36ad47af965346c", 16)
            | ("d6038a2b8b6f4cb5a524339a31dbb59a", 12) => (),
            _ => return Err(ErrorKind::Unsupported),
        }
        if ![3, 4, 11].iter().all(|key| header.contains_key(key)) {
            return Err(ErrorKind::Invalid);
        }
        fields.blocks()?;
        Ok(Self(bytes))
    }
}

impl AdmittedDatabase<'_> {
    pub(super) fn open(self, password: &str) -> Result<AuthenticatedDatabase, ErrorKind> {
        let Self(bytes) = self;
        if password.is_empty() {
            return Err(ErrorKind::PasswordRequired);
        }
        // get_xml verifies the encrypted file before handing back XML. Check
        // resource limits before the reader can expand legacy XML attachments
        // or recurse through nested groups. Drop the temporary before reopening.
        {
            let mut source = bytes;
            let xml = Zeroizing::new(
                Database::get_xml(&mut source, DatabaseKey::new().with_password(password))
                    .map_err(|_| ErrorKind::UnlockFailed)?,
            );
            Self::check_xml(&xml)?;
        }
        let db = Database::parse(bytes, DatabaseKey::new().with_password(password))
            .map_err(|_| ErrorKind::UnlockFailed)?;

        Ok(AuthenticatedDatabase(db))
    }
}

/// The temporary XML passed structural limits before the authenticated reopen.
pub(super) struct AuthenticatedDatabase(Database);
impl AuthenticatedDatabase {
    pub(super) fn plan(self) -> Result<PasswordManagerImportPlan, ErrorKind> {
        let Self(db) = self;
        let mut entries = Entries::default();
        entries.visit(&db.root(), db.recycle_bin().map(|group| group.id()), 0)?;
        Ok(entries.into())
    }
}
