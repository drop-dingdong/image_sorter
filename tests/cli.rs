#![cfg(not(feature = "legacy"))]

#[test]
fn editor_only_binary_rejects_legacy_before_creating_a_window() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_image_sorter"))
        .arg("--legacy")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("--features legacy"));
}
