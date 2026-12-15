//! Replays `spec/vectors/sound.json` through the policy gate. The Qt twin
//! replays the same file, so both toolkits gate sounds identically.
#![cfg(feature = "sound")]

use arcade_link::sound::{events, Env, Gate};
use serde_json::Value;
use std::path::Path;
use std::time::{Duration, Instant};

#[test]
fn sound_vectors() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../spec/vectors/sound.json");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let cases = v["cases"].as_array().unwrap();
    assert!(cases.len() >= 15);
    for case in cases {
        let name = case["name"].as_str().unwrap();
        let env: Env = serde_json::from_value(case["env"].clone()).unwrap();
        let start = Instant::now();
        let mut gate = Gate::new(start);
        let steps = case["steps"].as_array().unwrap();
        let expect = case["expect"].as_array().unwrap();
        assert_eq!(steps.len(), expect.len(), "{name}");
        for (i, (step, want)) in steps.iter().zip(expect).enumerate() {
            let at = start + Duration::from_millis(step["at_ms"].as_u64().unwrap());
            let got = events().get(step["event"].as_str().unwrap()).and_then(|e| gate.decide(e, at, &env));
            match want.as_f64() {
                None => assert!(got.is_none(), "{name} step {i}: want silence, got {got:?}"),
                Some(w) => {
                    let g = got.unwrap_or_else(|| panic!("{name} step {i}: want {w}, got silence"));
                    assert!((f64::from(g) - w).abs() < 0.0005, "{name} step {i}: want {w}, got {g}");
                }
            }
        }
    }
}
