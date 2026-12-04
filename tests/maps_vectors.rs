//! The `maps` conformance vectors under `vectors/namespaces/maps/`, run through the namespace
//! dispatch an indexer calls. Each case is a stored post (as JSON, or as raw `bytes`) at a path
//! (the file's `default_path` unless the case names one), and either reads (`valid`, with the
//! `expect`ed namespace, kind and owner) or fails with an error containing `error`.
#![cfg(all(feature = "namespaced-posts", not(target_arch = "wasm32")))]

use pubky_social_specs::{NamespacedPost, NamespacedPostBody};
use serde_json::Value;
use std::path::Path;

const KINDS: [&str; 5] = ["paid", "condition", "found", "access", "review"];

fn run_file(name: &str) -> (usize, usize) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("vectors/namespaces/maps")
        .join(format!("{name}.json"));
    let file: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let default_path = file["default_path"].as_str().unwrap();
    let (mut valid, mut invalid) = (0, 0);
    for case in file["cases"].as_array().unwrap() {
        let label = format!("{name}: {}", case["name"].as_str().unwrap());
        let at = case["path"].as_str().unwrap_or(default_path);
        let bytes = match case.get("bytes") {
            Some(raw) => raw.as_str().unwrap().as_bytes().to_vec(),
            None => serde_json::to_vec(&case["post"]).unwrap(),
        };
        let read = NamespacedPost::from_path_and_bytes(at, &bytes);
        match case["error"].as_str() {
            None => {
                assert_eq!(
                    case["valid"], true,
                    "{label}: a case is valid or names an error"
                );
                let post = read.unwrap_or_else(|e| panic!("{label}: {e}"));
                let expect = &case["expect"];
                let namespace = expect["namespace"].as_str().unwrap_or("maps");
                assert_eq!(post.namespace, namespace, "{label}");
                if let Some(kind) = expect["kind"].as_str() {
                    assert_eq!(post.kind(), kind, "{label}");
                }
                if let Some(owner) = expect["owner"].as_str() {
                    assert_eq!(
                        post.owner.as_ref().map(|o| o.as_ref()),
                        Some(owner),
                        "{label}"
                    );
                }
                if namespace == "maps" {
                    let NamespacedPostBody::Maps(maps) = &post.body else {
                        panic!("{label}: not read as a maps post")
                    };
                    // A valid maps post's document always parses
                    maps.document().unwrap_or_else(|e| panic!("{label}: {e}"));
                }
                // The accessors read the envelope as stored
                assert_eq!(post.parent(), case["post"]["parent"].as_str(), "{label}");
                assert_eq!(post.embed(), case["post"]["embed"].as_str(), "{label}");
                valid += 1;
            }
            Some(want) => {
                let e = match read {
                    Ok(_) => panic!("{label}: expected an error containing {want:?}"),
                    Err(e) => e,
                };
                assert!(e.starts_with("Validation Error"), "{label}: {e}");
                assert!(e.contains(want), "{label}: {e:?} does not contain {want:?}");
                invalid += 1;
            }
        }
    }
    (valid, invalid)
}

#[test]
fn every_kind_has_valid_and_invalid_vectors_and_they_hold() {
    for kind in KINDS {
        let (valid, invalid) = run_file(kind);
        assert!(
            valid >= 3 && invalid >= 5,
            "{kind}: {valid} valid, {invalid} invalid"
        );
    }
}

#[test]
fn the_envelope_vectors_hold() {
    let (valid, invalid) = run_file("envelope");
    assert!(
        valid >= 3 && invalid >= 10,
        "{valid} valid, {invalid} invalid"
    );
}

#[test]
fn every_vector_file_is_run() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("vectors/namespaces/maps");
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    let mut want: Vec<String> = KINDS
        .iter()
        .chain(&["envelope"])
        .map(|k| format!("{k}.json"))
        .collect();
    want.sort();
    assert_eq!(names, want);
}
