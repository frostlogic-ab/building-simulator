use std::process::Command;

fn stdout_of(arg: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_bsim-bms"))
        .arg(arg)
        .output()
        .expect("bsim-bms should start");
    assert!(output.status.success(), "{arg} failed: {output:?}");
    String::from_utf8(output.stdout).expect("output should be UTF-8")
}

#[test]
fn version_prints_name_and_version() {
    let expected = concat!("bsim-bms ", env!("CARGO_PKG_VERSION"));
    assert_eq!(stdout_of("--version").trim_end(), expected);
}

#[test]
fn help_describes_the_program() {
    let help = stdout_of("--help");
    assert!(help.contains(env!("CARGO_PKG_DESCRIPTION")), "{help}");
    assert!(help.contains("Usage: bsim-bms"), "{help}");
}
