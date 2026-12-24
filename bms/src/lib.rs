//! The building management system: it runs a building over the network protocols,
//! as a real one does, and knows nothing else about it.

pub mod config;
pub mod control;
pub mod modbus_client;
pub mod points;
pub mod schedule;
pub mod time;
