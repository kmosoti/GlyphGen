#![forbid(unsafe_code)]

//! Pure port trait boundaries separating [`glyphgen_kernel`] from outer I/O adapters.

use std::fmt;

use glyphgen_kernel::KernelError;
use glyphgen_kernel::graph::{CareerGraph, GraphEdge, GraphNode, NodeId};
use glyphgen_kernel::llm::LlmPrompt;
use glyphgen_kernel::resume::{FontFamily, OutputFormat, ResolvedResume, SecretContact};

/// Error surfaced by an adapter implementing a GlyphGen port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortError {
    Kernel(KernelError),
    Storage(String),
    Transport(String),
    Render(String),
    Verification(String),
    Io(String),
}

impl fmt::Display for PortError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Kernel(err) => write!(f, "{err}"),
            Self::Storage(msg) => write!(f, "storage error: {msg}"),
            Self::Transport(msg) => write!(f, "transport error: {msg}"),
            Self::Render(msg) => write!(f, "render error: {msg}"),
            Self::Verification(msg) => write!(f, "verification failed: {msg}"),
            Self::Io(msg) => write!(f, "io error: {msg}"),
        }
    }
}

impl std::error::Error for PortError {}

impl From<KernelError> for PortError {
    fn from(value: KernelError) -> Self {
        Self::Kernel(value)
    }
}

/// Durable graph storage port (e.g., SQLite).
pub trait GraphStore {
    fn init_schema(&self) -> Result<(), PortError>;
    fn load_graph(&self) -> Result<CareerGraph, PortError>;
    fn commit_mutation(
        &self,
        nodes: &[GraphNode],
        edges: &[GraphEdge],
        audit_note: &str,
    ) -> Result<(), PortError>;
    fn search_nodes(&self, query: &str) -> Result<Vec<GraphNode>, PortError>;
    fn lineage(&self, node_id: &str) -> Result<Vec<NodeId>, PortError>;
}

/// Quarantined LLM completion port returning raw JSON text.
pub trait LlmPort {
    fn complete(&self, prompt: &LlmPrompt) -> Result<String, PortError>;
}

/// Optional local-only PII secret overlay port.
pub trait SecretOverlayPort {
    fn load_secrets(&self) -> Result<Option<SecretContact>, PortError>;
}

/// Deterministic embedded font pack provider.
pub trait FontPackPort {
    fn font_blobs(&self, family: FontFamily) -> Result<Vec<&'static [u8]>, PortError>;
}

/// Output artifact renderer from a validated [`ResolvedResume`] IR.
pub trait DocumentRenderer {
    fn format(&self) -> OutputFormat;
    fn render(&self, resume: &ResolvedResume) -> Result<Vec<u8>, PortError>;
}

/// Post-render verification report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerificationReport {
    pub format: OutputFormat,
    pub page_count: Option<usize>,
    pub checks_passed: Vec<String>,
}

/// Post-render compliance & structural artifact gate.
pub trait ArtifactVerifier {
    fn format(&self) -> OutputFormat;
    fn verify(
        &self,
        resume: &ResolvedResume,
        bytes: &[u8],
    ) -> Result<VerificationReport, PortError>;
}
