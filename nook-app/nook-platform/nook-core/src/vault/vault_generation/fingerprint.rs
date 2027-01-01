//! Persistent binding between an admitted source snapshot and its staged copy.
//! The digest covers only the five stores of the vault generation and their
//! complete typed rows. The publication control store is outside that image.

use sha2::{Digest, Sha256};

use super::{VaultGenerationImage, VaultGenerationStoreV1, VaultGenerationValue};
use crate::Sha256Hex;

impl VaultGenerationStoreV1 {
    fn hash_name(self, hash: &mut Sha256) {
        let name = match self {
            Self::Vault => "vault",
            Self::Events => "events",
            Self::Projections => "projections",
            Self::ProviderReceipts => "provider_receipts",
            Self::Outbox => "outbox",
        };
        VaultGenerationImage::hash_field(hash, name.as_bytes());
    }
}

impl VaultGenerationImage {
    /// SHA-256 over UTF-8 store names in `ALL` order, then each store's
    /// rows in binary UTF-8 key order. Lengths and counts are unsigned
    /// big-endian 64-bit integers on both browser WASM and native targets.
    /// Values are tagged text (0), bytes (1), or an ordered text list (2).
    #[must_use]
    pub fn fingerprint(&self) -> Sha256Hex {
        let mut hash = Sha256::new();
        hash.update(b"nook/vault-generation-image/v1\0");
        // Every image contains these stores, including empty ones.
        for (store, records) in &self.stores {
            store.hash_name(&mut hash);
            hash.update((records.len() as u64).to_be_bytes());
            for (key, value) in records {
                Self::hash_field(&mut hash, key.as_bytes());
                match value {
                    VaultGenerationValue::Text(text) => {
                        hash.update([0]);
                        Self::hash_field(&mut hash, text.as_bytes());
                    }
                    VaultGenerationValue::Bytes(bytes) => {
                        hash.update([1]);
                        Self::hash_field(&mut hash, bytes);
                    }
                    VaultGenerationValue::TextList(list) => {
                        hash.update([2]);
                        hash.update((list.len() as u64).to_be_bytes());
                        for text in list {
                            Self::hash_field(&mut hash, text.as_bytes());
                        }
                    }
                }
            }
        }
        Sha256Hex::from_trusted(hex::encode(hash.finalize()))
    }

    fn hash_field(hash: &mut Sha256, bytes: &[u8]) {
        hash.update((bytes.len() as u64).to_be_bytes());
        hash.update(bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::VaultGenerationStore;
    use std::collections::{BTreeMap, BTreeSet};

    struct FingerprintFixture;
    impl FingerprintFixture {
        fn digest(
            rows: impl IntoIterator<Item = (VaultGenerationStore, &'static str, VaultGenerationValue)>,
        ) -> anyhow::Result<Sha256Hex> {
            let mut stores: BTreeMap<_, Vec<_>> = VaultGenerationStore::ALL
                .into_iter()
                .map(|store| (store, Vec::new()))
                .collect();
            for (store, key, value) in rows {
                stores
                    .entry(store)
                    .or_default()
                    .push((key.to_owned(), value));
            }
            Ok(VaultGenerationImage::try_from(stores)?.fingerprint())
        }
    }

    #[test]
    fn persistent_digest_has_a_stable_vector_independent_of_scan_order() -> anyhow::Result<()> {
        use crate::VaultGenerationStoreV1::{ProviderReceipts, Vault};
        let rows = [
            (Vault, "k", VaultGenerationValue::Text("κ".into())),
            (
                ProviderReceipts,
                "binary",
                VaultGenerationValue::Bytes(vec![0, 255]),
            ),
            (
                ProviderReceipts,
                "floor",
                VaultGenerationValue::TextList(vec!["a".into(), "β".into()]),
            ),
        ];
        // Independently computed from the wire framing using Node's SHA-256.
        let expected = "30c38bf6bc53d65c28b0bca2dd4c609fed9f35b7b65044f773d7f7bb3eddcdf3";
        assert_eq!(FingerprintFixture::digest(rows.clone())?.as_str(), expected);
        assert_eq!(
            FingerprintFixture::digest(rows.into_iter().rev())?.as_str(),
            expected
        );
        Ok(())
    }

    #[test]
    fn typed_values_fields_rows_and_list_items_have_distinct_encodings() -> anyhow::Result<()> {
        use crate::VaultGenerationStoreV1::{Projections, Vault};
        use crate::VaultGenerationValueV1::{Bytes, Text, TextList};
        let distinct = [
            vec![(Vault, "ab", Text("c".into()))],
            vec![(Vault, "a", Text("bc".into()))],
            vec![(Projections, "ab", Text("c".into()))],
            vec![(Vault, "ab", Bytes(vec![b'c']))],
            vec![(Vault, "ab", TextList(vec!["c".into()]))],
            vec![(Vault, "ab", TextList(vec!["c".into(), String::new()]))],
            vec![(Vault, "ab", TextList(vec![String::new(), "c".into()]))],
            vec![
                (Vault, "ab", Text("c".into())),
                (Vault, "", Text(String::new())),
            ],
        ];
        let mut digests = BTreeSet::new();
        for rows in distinct {
            assert!(digests.insert(FingerprintFixture::digest(rows)?));
        }
        Ok(())
    }
}
