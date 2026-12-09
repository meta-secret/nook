//! Landing message identifiers predate the nested vault catalogs and keep
//! their dotted spelling in a single flat feature-owned object.
use serde::de::{Deserializer, Error, MapAccess, Visitor};
use std::{collections::BTreeMap, fmt};

pub(super) type Messages = BTreeMap<String, String>;

struct Catalog;

impl<'de> Visitor<'de> for Catalog {
    type Value = Messages;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a flat object of unique landing message paths and texts")
    }

    fn visit_map<M: MapAccess<'de>>(self, mut source: M) -> Result<Messages, M::Error> {
        let mut messages = Messages::new();
        while let Some((key, text)) = source.next_entry::<String, String>()? {
            if !key.split('.').all(|segment| {
                !segment.is_empty()
                    && segment
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            }) || text.is_empty()
            {
                return Err(M::Error::custom(format!("invalid landing message {key}")));
            }
            if messages.insert(key.clone(), text).is_some() {
                return Err(M::Error::custom(format!("duplicate landing key {key}")));
            }
        }
        Ok(messages)
    }
}

pub(super) fn read(bytes: &[u8]) -> serde_json::Result<Messages> {
    let mut decoder = serde_json::Deserializer::from_slice(bytes);
    let messages = (&mut decoder).deserialize_map(Catalog)?;
    decoder.end()?;
    Ok(messages)
}
