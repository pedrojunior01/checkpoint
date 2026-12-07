//! checkpoint-core
//!
//! Tipos e structs centrais compartilhados por todos os módulos do checkpoint.

pub mod autostart;
pub mod config;
pub mod error;
pub mod models;
pub mod path;

#[cfg(test)]
mod tests;
