#[test]
fn version_works_without_a_desktop() {
    for flag in ["--version", "-V"] {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_image_sorter"))
            .arg(flag)
            .output()
            .unwrap();
        assert!(result.status.success());
        assert_eq!(
            String::from_utf8(result.stdout).unwrap().trim(),
            concat!("Image Sorter ", env!("CARGO_PKG_VERSION"))
        );
    }
}

#[cfg(not(feature = "legacy"))]
#[test]
fn editor_only_binary_rejects_legacy_before_creating_a_window() {
    let result = std::process::Command::new(env!("CARGO_BIN_EXE_image_sorter"))
        .arg("--legacy")
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&result.stderr).contains("--features legacy"));
}
