use std::process::Command;

fn stdout_of(arg: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .arg(arg)
        .output()
        .expect("bsim-core should start");
    assert!(output.status.success(), "{arg} failed: {output:?}");
    String::from_utf8(output.stdout).expect("output should be UTF-8")
}

#[test]
fn version_prints_name_and_version() {
    let expected = concat!("bsim-core ", env!("CARGO_PKG_VERSION"));
    assert_eq!(stdout_of("--version").trim_end(), expected);
}

#[test]
fn help_describes_the_program() {
    let help = stdout_of("--help");
    assert!(help.contains(env!("CARGO_PKG_DESCRIPTION")), "{help}");
    assert!(help.contains("Usage: bsim-core"), "{help}");
}

#[test]
fn check_prints_ok_for_a_valid_building() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../buildings/one-room");
    let output = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .args(["check", folder])
        .output()
        .expect("bsim-core should start");
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout.trim_ascii(), b"ok");
}

#[test]
fn check_says_whether_a_moment_can_be_opened() {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../buildings/one-room");
    let file = tempfile::NamedTempFile::new().expect("a temporary file");
    std::fs::write(file.path(), r#"{ "format_version": 1000 }"#).expect("a file");
    let output = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .args(["check", folder, "--moment"])
        .arg(file.path())
        .output()
        .expect("bsim-core should start");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("a newer version of Building Simulator"),
        "{text}"
    );
}

#[test]
fn check_fails_for_a_folder_without_a_building() {
    let output = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .args(["check", env!("CARGO_MANIFEST_DIR")])
        .output()
        .expect("bsim-core should start");
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.starts_with("building.json: "), "{text}");
}
