//! Point-in-time checkpoint export/restore (#436).
//!
//! A [`Snapshot`] captures the indexer cursor and projection state *together*
//! with schema version, network identity and a SHA-256 integrity digest, so a
//! restore can reject a snapshot from another network, an incompatible schema,
//! or one that was corrupted/truncated. Restore never applies a partial
//! snapshot: validation happens before any state is returned.

use sha2::{Digest, Sha256};

pub const SNAPSHOT_FORMAT: u32 = 1;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub format: u32,
    pub schema_version: u32,
    pub network_passphrase: String,
    pub contract_id: String,
    /// Next ledger to index.
    pub cursor_ledger: u64,
    /// Highest ledger reflected in `projection`; must equal `cursor_ledger - 1`.
    pub projection_ledger: u64,
    pub projection: Vec<(String, String)>,
    pub digest: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RestoreError {
    UnsupportedFormat,
    SchemaMismatch { expected: u32, found: u32 },
    NetworkMismatch,
    ContractMismatch,
    Inconsistent,
    Corrupted,
}

fn compute(s: &Snapshot) -> String {
    let mut h = Sha256::new();
    let mut put = |b: &[u8]| {
        h.update((b.len() as u64).to_be_bytes());
        h.update(b);
    };
    put(&s.format.to_be_bytes());
    put(&s.schema_version.to_be_bytes());
    put(s.network_passphrase.as_bytes());
    put(s.contract_id.as_bytes());
    put(&s.cursor_ledger.to_be_bytes());
    put(&s.projection_ledger.to_be_bytes());
    for (k, v) in &s.projection {
        put(k.as_bytes());
        put(v.as_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Export cursor and projection from one consistent view (caller supplies
/// both from the same transaction; mismatched ledgers are refused).
pub fn export(
    schema_version: u32,
    network_passphrase: &str,
    contract_id: &str,
    cursor_ledger: u64,
    projection_ledger: u64,
    mut projection: Vec<(String, String)>,
) -> Result<Snapshot, RestoreError> {
    if cursor_ledger != projection_ledger + 1 {
        return Err(RestoreError::Inconsistent);
    }
    projection.sort();
    let mut s = Snapshot {
        format: SNAPSHOT_FORMAT,
        schema_version,
        network_passphrase: network_passphrase.into(),
        contract_id: contract_id.into(),
        cursor_ledger,
        projection_ledger,
        projection,
        digest: String::new(),
    };
    s.digest = compute(&s);
    Ok(s)
}

/// Validate a snapshot against the running deployment before restoring.
pub fn validate(
    s: &Snapshot,
    schema_version: u32,
    network_passphrase: &str,
    contract_id: &str,
) -> Result<(), RestoreError> {
    if s.format != SNAPSHOT_FORMAT {
        return Err(RestoreError::UnsupportedFormat);
    }
    if s.digest != compute(s) {
        return Err(RestoreError::Corrupted);
    }
    if s.schema_version != schema_version {
        return Err(RestoreError::SchemaMismatch { expected: schema_version, found: s.schema_version });
    }
    if s.network_passphrase != network_passphrase {
        return Err(RestoreError::NetworkMismatch);
    }
    if s.contract_id != contract_id {
        return Err(RestoreError::ContractMismatch);
    }
    if s.cursor_ledger != s.projection_ledger + 1 {
        return Err(RestoreError::Inconsistent);
    }
    Ok(())
}

/// Restore: returns `(cursor, projection)` only if validation passes.
pub fn restore(
    s: &Snapshot,
    schema_version: u32,
    network_passphrase: &str,
    contract_id: &str,
) -> Result<(u64, Vec<(String, String)>), RestoreError> {
    validate(s, schema_version, network_passphrase, contract_id)?;
    Ok((s.cursor_ledger, s.projection.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> Snapshot {
        export(3, "Test SDF Network", "CABC", 101, 100, vec![("b".into(), "2".into()), ("a".into(), "1".into())]).unwrap()
    }

    #[test]
    fn round_trip_restores_cursor_and_state() {
        let (cur, proj) = restore(&snap(), 3, "Test SDF Network", "CABC").unwrap();
        assert_eq!(cur, 101);
        assert_eq!(proj[0].0, "a"); // canonical order
    }

    #[test]
    fn export_is_deterministic_regardless_of_input_order() {
        let a = export(3, "n", "c", 2, 1, vec![("x".into(), "1".into()), ("y".into(), "2".into())]).unwrap();
        let b = export(3, "n", "c", 2, 1, vec![("y".into(), "2".into()), ("x".into(), "1".into())]).unwrap();
        assert_eq!(a.digest, b.digest);
    }

    #[test]
    fn rejects_identity_and_schema_mismatches() {
        let s = snap();
        assert_eq!(validate(&s, 4, "Test SDF Network", "CABC"), Err(RestoreError::SchemaMismatch { expected: 4, found: 3 }));
        assert_eq!(validate(&s, 3, "Public Global Stellar Network", "CABC"), Err(RestoreError::NetworkMismatch));
        assert_eq!(validate(&s, 3, "Test SDF Network", "COTHER"), Err(RestoreError::ContractMismatch));
    }

    #[test]
    fn detects_tampering_and_truncation() {
        let mut s = snap();
        s.projection[0].1 = "tampered".into();
        assert_eq!(validate(&s, 3, "Test SDF Network", "CABC"), Err(RestoreError::Corrupted));
        let mut s = snap();
        s.projection.pop();
        assert_eq!(validate(&s, 3, "Test SDF Network", "CABC"), Err(RestoreError::Corrupted));
        let mut s = snap();
        s.cursor_ledger = 500;
        assert_eq!(validate(&s, 3, "Test SDF Network", "CABC"), Err(RestoreError::Corrupted));
    }

    #[test]
    fn rejects_inconsistent_export_and_unknown_format() {
        assert_eq!(export(3, "n", "c", 10, 5, vec![]), Err(RestoreError::Inconsistent));
        let mut s = snap();
        s.format = 99;
        assert_eq!(validate(&s, 3, "Test SDF Network", "CABC"), Err(RestoreError::UnsupportedFormat));
    }

    #[test]
    fn restore_returns_nothing_on_failure() {
        let mut s = snap();
        s.digest = "00".into();
        assert!(restore(&s, 3, "Test SDF Network", "CABC").is_err());
    }
}
