//! The building management system: it runs a building over the network protocols,
//! as a real one does, and knows nothing else about it.

pub mod alarms;
pub mod api;
pub mod config;
pub mod control;
pub mod modbus_client;
pub mod past;
pub mod points;
pub mod run;
pub mod schedule;
pub mod time;
pub mod trends;
