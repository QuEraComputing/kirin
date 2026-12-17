#![cfg(feature = "serde")]

use kirin::ir::{Id, SSAValue};

#[test]
fn zero_based_ids_keep_their_serialized_values() {
    for i in [0, 1, u32::MAX - 1] {
        let json = i.to_string();
        let value: SSAValue = serde_json::from_str(&json).unwrap();
        assert_eq!(Id::from(value).raw(), i as usize);
        assert_eq!(serde_json::to_string(&value).unwrap(), json);
    }
    for invalid in ["4294967295", "4294967296", "18446744073709551615", "-1"] {
        assert!(serde_json::from_str::<SSAValue>(invalid).is_err());
    }
}
