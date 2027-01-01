use super::ExtensionPairingStateError;
use serde::{Deserialize, Serialize};
use tsify::Tsify;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Tsify)]
#[serde(try_from = "f64")]
#[tsify(type = "number")]
pub struct ExtensionPairingApprovalEpochMilliseconds(u64);

impl ExtensionPairingApprovalEpochMilliseconds {
    pub const MINIMUM: Self = Self(1);
}

impl TryFrom<f64> for ExtensionPairingApprovalEpochMilliseconds {
    type Error = ExtensionPairingStateError;

    #[cfg_attr(
        dylint_lib = "nook_domain_api",
        expect(
            raw_numeric_public_api,
            reason = "serialization boundary: JavaScript supplies numeric epoch milliseconds"
        )
    )]
    fn try_from(value: f64) -> Result<Self, Self::Error> {
        const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;
        match value {
            1.0..=MAX_SAFE_INTEGER if value.fract() == 0.0 => {
                // All JavaScript-safe positive integers fit exactly in u64.
                let millis = format!("{value:.0}")
                    .parse()
                    .map_err(|_| ExtensionPairingStateError::InvalidGrant)?;
                Ok(Self(millis))
            }
            _ => Err(ExtensionPairingStateError::InvalidGrant),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn approval_timestamp_has_total_equality_and_ordering() -> anyhow::Result<()> {
        let earlier = ExtensionPairingApprovalEpochMilliseconds::try_from(1_784_937_600_000.0)?;
        let same = ExtensionPairingApprovalEpochMilliseconds::try_from(1_784_937_600_000.0)?;
        let later = ExtensionPairingApprovalEpochMilliseconds::try_from(1_784_937_600_001.0)?;

        assert_eq!(earlier, same);
        assert_eq!(earlier.cmp(&same), Ordering::Equal);
        assert_eq!(earlier.cmp(&later), Ordering::Less);
        assert_eq!(later.cmp(&earlier), Ordering::Greater);
        Ok(())
    }

    #[test]
    fn approval_timestamp_preserves_numeric_wire_with_exact_integer_precision() -> anyhow::Result<()>
    {
        let timestamp =
            ExtensionPairingApprovalEpochMilliseconds::try_from(9_007_199_254_740_991.0)?;

        let previous =
            ExtensionPairingApprovalEpochMilliseconds::try_from(9_007_199_254_740_990.0)?;
        assert!(previous < timestamp);
        assert_eq!(serde_json::to_string(&timestamp)?, "9007199254740991");
        let decoded: ExtensionPairingApprovalEpochMilliseconds =
            serde_json::from_str("9007199254740991")?;
        assert_eq!(decoded, timestamp);
        assert!(decoded > previous);
        Ok(())
    }

    #[test]
    fn approval_timestamp_rejects_invalid_or_unsafe_numeric_milliseconds() {
        for value in [
            f64::NAN,
            f64::INFINITY,
            f64::NEG_INFINITY,
            -1.0,
            0.0,
            1.5,
            9_007_199_254_740_992.0,
        ] {
            assert!(ExtensionPairingApprovalEpochMilliseconds::try_from(value).is_err());
        }
        for malformed in [
            "-1",
            "0",
            "1.5",
            "9007199254740992",
            r#""2026-07-25T00:00:00.000Z""#,
        ] {
            assert!(
                serde_json::from_str::<ExtensionPairingApprovalEpochMilliseconds>(malformed)
                    .is_err()
            );
        }
    }
}
