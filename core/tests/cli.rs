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
fn check_warns_about_equipment_that_is_not_connected() {
    let one_room = concat!(env!("CARGO_MANIFEST_DIR"), "/../buildings/one-room");
    let folder = tempfile::TempDir::new().expect("a temporary folder");
    for file in std::fs::read_dir(one_room).expect("the folder") {
        let file = file.expect("a file");
        if file.path().is_file() {
            std::fs::copy(file.path(), folder.path().join(file.file_name())).expect("a copy");
        }
    }
    std::fs::write(
        folder.path().join("connections.json"),
        r#"{ "connections": [] }"#,
    )
    .expect("a file");
    let output = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .arg("check")
        .arg(folder.path())
        .output()
        .expect("bsim-core should start");
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    assert_eq!(lines.next(), Some("ok"));
    // Six of the air handling unit, two of the heating water and two of the valve.
    let warnings: Vec<_> = lines.collect();
    assert_eq!(warnings.len(), 10, "{text}");
    assert_eq!(
        warnings[0],
        "warning: connections.json: connections: nothing is connected to the port \
         \"exhaust-air\" of \"ahu-1\". The equipment does nothing until it is connected"
    );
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

/// `args` with the templates of the program, and with nothing of the person who runs this.
fn with_templates(args: &[&str]) -> std::process::Output {
    let nobody = tempfile::tempdir().expect("a temporary folder");
    Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .args(args)
        .args([
            "--templates",
            concat!(env!("CARGO_MANIFEST_DIR"), "/../templates"),
        ])
        .env("BSIM_USER_FOLDER", nobody.path())
        .output()
        .expect("bsim-core should start")
}

#[test]
fn a_template_is_listed_and_copied_without_a_building_that_runs() {
    let listed = with_templates(&["templates"]);
    assert!(listed.status.success(), "{listed:?}");
    let list: serde_json::Value = serde_json::from_slice(&listed.stdout).expect("JSON");
    assert_eq!(list["problems"], serde_json::json!([]));
    let template = &list["templates"][0];
    let id = template["id"].as_str().expect("an id");
    assert!(template["options"][0]["kind"]["default"].is_string());

    let folder = tempfile::tempdir().expect("a temporary folder");
    let new = folder.path().join("new");
    let new = new.to_str().expect("a path in UTF-8");
    let options = r#"{"name":"By hand","people":25}"#;
    let copied = with_templates(&["copy-template", id, new, "--options", options]);
    assert!(copied.status.success(), "{copied:?}");
    let copy: serde_json::Value = serde_json::from_slice(&copied.stdout).expect("JSON");
    assert_eq!(copy["folder"], new);
    let moment = copy["moment"].as_str().expect("a saved moment");
    let checked = Command::new(env!("CARGO_BIN_EXE_bsim-core"))
        .args(["check", new, "--moment", moment])
        .output()
        .expect("bsim-core should start");
    assert_eq!(checked.stdout.trim_ascii(), b"ok", "{checked:?}");
    let building = std::fs::read_to_string(format!("{new}/building.json")).expect("a building");
    assert!(building.contains("By hand"), "{building}");

    // The folder is not empty any more.
    let again = with_templates(&["copy-template", id, new]);
    assert_eq!(again.status.code(), Some(1), "{again:?}");
    let why = String::from_utf8_lossy(&again.stderr);
    assert!(why.contains("Choose a new folder"), "{why}");
}
