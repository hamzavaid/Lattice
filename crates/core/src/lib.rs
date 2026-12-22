//! Shared Lattice operations.

use serde::Serialize;
use std::path::PathBuf;

pub mod access;
pub mod index;
pub mod memory;
pub mod privacy;
pub mod project;
pub mod retrieval;
pub mod store;

/// An explicit data root keeps application operations independent of the checkout.
#[derive(Debug, Clone)]
pub struct Config {
    pub data_root: PathBuf,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub project_count: u64,
    pub listening: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retrieval: Option<retrieval::RetrievalMetrics>,
}

pub fn status(_config: &Config) -> Status {
    Status {
        project_count: 0,
        listening: false,
        retrieval: None,
    }
}
