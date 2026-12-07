#![forbid(unsafe_code)]

//! Pure sans-I/O career-graph domain model, ATS/privacy linters, LLM prompt/proposal
//! validation, and single-IR `ResolvedResume` projection.

pub mod ats;
pub mod graph;
pub mod llm;
pub mod resume;

use std::fmt;

/// Error returned by pure sans-I/O kernel operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KernelError {
    InvalidDate(String),
    InvalidDateRange {
        node_id: String,
        start: String,
        end: String,
    },
    MissingNode(String),
    DuplicateNode(String),
    DuplicateEdge(String),
    CycleDetected {
        kind: &'static str,
        edge_id: String,
    },
    VariantNotFound(String),
    InvalidVariant(String),
    InvalidProposal(String),
    UngroundedEvidence {
        title: String,
    },
    HallucinatedNode(String),
    UnverifiedNode(String),
    InvalidStyle(String),
}

impl fmt::Display for KernelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDate(v) => write!(f, "invalid YYYY-MM date: {v}"),
            Self::InvalidDateRange { node_id, start, end } => {
                write!(f, "node {node_id} has start_date {start} after end_date {end}")
            }
            Self::MissingNode(id) => write!(f, "missing graph node: {id}"),
            Self::DuplicateNode(id) => write!(f, "duplicate graph node: {id}"),
            Self::DuplicateEdge(id) => write!(f, "duplicate graph edge: {id}"),
            Self::CycleDetected { kind, edge_id } => {
                write!(f, "cycle detected on {kind} edge: {edge_id}")
            }
            Self::VariantNotFound(id) => write!(f, "variant not found: {id}"),
            Self::InvalidVariant(msg) => write!(f, "invalid variant: {msg}"),
            Self::InvalidProposal(msg) => write!(f, "invalid LLM proposal: {msg}"),
            Self::UngroundedEvidence { title } => {
                write!(f, "ungrounded LLM claim without source quote match: {title}")
            }
            Self::HallucinatedNode(id) => {
                write!(f, "LLM referenced nonexistent node ID: {id}")
            }
            Self::UnverifiedNode(id) => {
                write!(f, "node {id} is not in Verified status")
            }
            Self::InvalidStyle(msg) => write!(f, "invalid style config: {msg}"),
        }
    }
}

impl std::error::Error for KernelError {}
