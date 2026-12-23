//! The BMS must reach the equipment only over the protocols, so it may never
//! depend on `bsim-core`, directly or through another crate.
//!
//! The check reads `Cargo.lock`, which Cargo brings up to date with
//! `bms/Cargo.toml` before it runs this test. The lock file holds every kind of
//! dependency (normal, dev, build, optional, per platform) under its real
//! package name, so renaming the dependency does not hide it.

use std::collections::BTreeSet;
use std::path::Path;

const BMS: &str = "bsim-bms";
const CORE: &str = "bsim-core";

/// The names of all packages that `root` depends on, directly or indirectly.
fn dependencies_of(root: &str, lock_file: &str) -> BTreeSet<String> {
    let lock: toml::Table = lock_file.parse().expect("Cargo.lock should be valid TOML");
    let packages = lock["package"].as_array().expect("a list of packages");
    assert!(
        packages.iter().any(|p| p["name"].as_str() == Some(root)),
        "{root} is missing from Cargo.lock"
    );

    let mut found = BTreeSet::new();
    let mut to_visit = vec![root.to_owned()];
    while let Some(name) = to_visit.pop() {
        for package in packages
            .iter()
            .filter(|p| p["name"].as_str() == Some(&name))
        {
            let Some(dependencies) = package.get("dependencies") else {
                continue;
            };
            for dependency in dependencies.as_array().expect("a list of dependencies") {
                // An entry is "name", "name version" or "name version (source)".
                let entry = dependency.as_str().expect("a dependency entry");
                let dependency = entry.split(' ').next().unwrap_or(entry);
                if found.insert(dependency.to_owned()) {
                    to_visit.push(dependency.to_owned());
                }
            }
        }
    }
    found
}

#[test]
fn bms_does_not_depend_on_core() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.lock");
    let lock_file = std::fs::read_to_string(&path).expect("Cargo.lock should be readable");
    assert!(
        !dependencies_of(BMS, &lock_file).contains(CORE),
        "{BMS} depends on {CORE}. The BMS may reach the equipment only over the protocols."
    );
}

#[test]
fn check_finds_an_indirect_dependency() {
    let lock_file = r#"
        [[package]]
        name = "bsim-bms"
        dependencies = ["shared 0.1.0"]

        [[package]]
        name = "shared"
        dependencies = ["bsim-core"]

        [[package]]
        name = "bsim-core"
    "#;
    assert!(dependencies_of(BMS, lock_file).contains(CORE));
}
