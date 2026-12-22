//! Scoped, deterministic retrieval and budgeted delivery.
mod delivery;
mod search;

use crate::{
    access::AccessError,
    index::IndexError,
    memory::{Category, MemoryError},
    privacy::PrivacyError,
    store::StoreError,
};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SearchRequest {
    pub project: String,
    pub root: PathBuf,
    pub query: String,
    pub include_history: bool,
    pub include_global: bool,
    pub explain: bool,
    pub category: Option<Category>,
    pub tag: Option<String>,
    pub developer_instruction: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeliveryMode {
    #[default]
    Full,
    Incremental,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ContextRequest {
    pub search: SearchRequest,
    pub budget: Option<usize>,
    pub mode: DeliveryMode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum ItemKind {
    DeveloperInstruction,
    Memory,
    GlobalMemory,
    File,
    Symbol,
    Relationship,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextItem {
    pub reference: String,
    pub kind: ItemKind,
    pub id: String,
    pub summary: String,
    pub provenance: String,
    pub score: u64,
    pub explanation: Option<String>,
    pub compact: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResponse {
    pub items: Vec<ContextItem>,
    pub warnings: Vec<ContextItem>,
    pub coverage_complete: bool,
    pub notice: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TokenEstimate {
    pub budget: usize,
    pub estimated: usize,
    pub method: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct ContextResponse {
    pub items: Vec<ContextItem>,
    pub warnings: Vec<ContextItem>,
    pub invalidated: Vec<String>,
    pub coverage_complete: bool,
    pub notice: Option<String>,
    pub omitted: usize,
    pub warnings_omitted: usize,
    pub tokens: TokenEstimate,
}

#[derive(Debug, Clone, Serialize)]
pub struct RetrievalMetrics {
    pub responses: u64,
    pub response_bytes: u64,
    pub skipped_repeats: u64,
    pub baseline_tokens: Option<u64>,
    pub baseline_responses: u64,
    pub estimated_tokens_avoided: Option<i64>,
    pub elapsed_micros: u64,
    pub estimate_method: &'static str,
}

impl Default for RetrievalMetrics {
    fn default() -> Self {
        Self {
            responses: 0,
            response_bytes: 0,
            skipped_repeats: 0,
            baseline_tokens: None,
            baseline_responses: 0,
            estimated_tokens_avoided: None,
            elapsed_micros: 0,
            estimate_method: "Conservative UTF-8 byte estimate; no model tokenizer or benchmark",
        }
    }
}

#[derive(Debug, Error)]
pub enum RetrievalError {
    #[error(transparent)]
    Access(#[from] AccessError),
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error(transparent)]
    Memory(#[from] MemoryError),
    #[error(transparent)]
    Privacy(#[from] PrivacyError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("Invalid retrieval request")]
    Invalid,
    #[error("Response budget cannot fit the required metadata or invalidations")]
    Budget,
    #[error("Reference is no longer available in the requested scope")]
    ReferenceUnavailable,
}

impl From<rusqlite::Error> for RetrievalError {
    fn from(error: rusqlite::Error) -> Self {
        StoreError::from(error).into()
    }
}
