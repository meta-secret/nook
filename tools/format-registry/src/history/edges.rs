//! Audit the exact set of approved child references in the checked release.
//! Snapshot verification separately matches each shape to the compiler.
use super::{BTreeSet, Path, Snapshot, Value};

#[derive(Default)]
struct References {
    nested: BTreeSet<(String, String)>,
    fixed: BTreeSet<(String, String)>,
}

impl References {
    fn collect(mut self, source: (&str, &Value)) -> Self {
        let (owner, wire) = source;
        let mut pending = vec![wire];
        while let Some(value) = pending.pop() {
            match value {
                Value::Object(fields) => {
                    if let Some(Value::String(id)) = fields.get("nested") {
                        assert_eq!(fields.len(), 2);
                        assert_eq!(fields["encoding"], "[version,payload]");
                        self.nested.insert((owner.into(), id.clone()));
                    }
                    if let Some(Value::String(id)) = fields.get("versioned") {
                        self.fixed.insert((owner.into(), id.clone()));
                    }
                    pending.extend(fields.values());
                }
                Value::Array(items) => pending.extend(items),
                _ => {}
            }
        }
        self
    }
}

#[test]
fn every_independent_child_is_tagged_and_signed_inputs_stay_fixed()
-> Result<(), Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("history.json");
    let archive = Snapshot::parse(&std::fs::read(&path)?, &path)?;
    let mut references = References::default();
    for entry in archive.objects {
        let current = entry.history.last().ok_or("missing active revision")?;
        references = references.collect((&entry.id, &current.wire));
    }
    let pairs = |entries: &[(&str, &str)]| {
        entries
            .iter()
            .map(|&(owner, child)| (owner.to_owned(), child.to_owned()))
            .collect::<BTreeSet<_>>()
    };
    assert_eq!(
        references.nested,
        pairs(&[
            ("stored-vault-yaml", "vault-name"),
            ("stored-vault-yaml", "vault-store-identity"),
            ("stored-vault-yaml", "device-mode"),
            ("stored-vault-yaml", "vault-type"),
            ("stored-vault-yaml", "replication-type"),
            ("stored-vault-yaml", "sentinel-configuration"),
            ("stored-vault-yaml", "record-type-declaration"),
            ("record-type-declaration", "secret-type"),
            ("local-identity-keyring", "wrapped-device-identity"),
            ("identity-event", "identity-provenance"),
            ("identity-provenance", "creation-rp-id"),
        ])
    );
    assert_eq!(
        references.fixed,
        pairs(&[
            // The identity draft adapter alone still consumes bare V1 evidence.
            ("identity-event", "identity-provenance"),
            // These types participate in canonical signed bodies.
            ("identity-event", "device-signing-public-key"),
            ("identity-event", "identity-control-operation"),
            ("identity-control-operation", "recovery-strength"),
            ("identity-control-operation", "device-signing-public-key"),
            ("identity-control-operation", "identity-mount-target"),
            ("identity-control-operation", "member-device"),
            ("identity-mount-target", "s3-key-prefix"),
            ("vault-event", "device-signing-public-key"),
            ("vault-event", "vault-operation"),
            ("vault-operation", "secret-type"),
            ("vault-operation", "device-signing-public-key"),
            ("vault-operation", "epoch-metadata-state"),
            ("vault-operation", "epoch-vault-name"),
            ("epoch-metadata-state", "record-type-declaration"),
            // Classification sees V1 records before conversion to projection V2.
            ("vault-meta-record", "secret-type"),
            ("vault-meta-record", "device-signing-public-key"),
        ])
    );
    Ok(())
}
