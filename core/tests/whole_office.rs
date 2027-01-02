//! The tests that run a whole building for hours or days, in one program.
//!
//! `cargo test` runs one program after another, and the tests inside a program side by side.
//! Each of these files has a test that takes a minute or more, so as programs of their own they
//! take most of the time of all tests. `core/Cargo.toml` leaves them out as programs, so that
//! each test runs once. One file still runs alone when it is named:
//! `cargo test -p bsim-core --test office`.

#![allow(clippy::duplicate_mod, reason = "each file also runs alone")]

#[path = "borehole.rs"]
mod borehole;
#[path = "chilled_water.rs"]
mod chilled_water;
#[path = "cold_rooms.rs"]
mod cold_rooms;
#[path = "office.rs"]
mod office;
#[path = "office_dependencies.rs"]
mod office_dependencies;
#[path = "office_options.rs"]
mod office_options;
#[path = "run_file.rs"]
mod run_file;
#[path = "vav.rs"]
mod vav;
