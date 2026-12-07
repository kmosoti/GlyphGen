#![forbid(unsafe_code)]

//! Feature-gated public SDK facade for GlyphGen.

use std::fmt;

pub use glyphgen_kernel as kernel;
pub use glyphgen_ports as ports;

#[cfg(feature = "llm")]
pub use glyphgen_llm_fake as llm_fake;
#[cfg(feature = "llm")]
pub use glyphgen_llm_openai_compat as llm_openai_compat;
#[cfg(feature = "docx")]
pub use glyphgen_render_docx as render_docx;
#[cfg(feature = "pdf")]
pub use glyphgen_render_pdf as render_pdf;
#[cfg(feature = "sqlite")]
pub use glyphgen_store_sqlite as store_sqlite;

use glyphgen_kernel::KernelError;
use glyphgen_kernel::ats::{LintViolation, lint_ats, lint_privacy};
use glyphgen_kernel::graph::CareerGraph;
use glyphgen_kernel::llm::{
    SequencingPlan, ValidatedIngestion, build_extraction_prompt, build_sequencing_prompt,
    sequencing_plan_to_graph_mutation, validate_extraction_proposal, validate_sequencing_plan,
};
use glyphgen_kernel::resume::{
    PrivacyPolicy, ResolvedResume, SecretContact, StyleConfig, project_resume,
};
use glyphgen_ports::{
    ArtifactVerifier, DocumentRenderer, GraphStore, LlmPort, PortError, VerificationReport,
};

/// SDK-level orchestration error.
#[derive(Debug)]
pub enum SdkError {
    Kernel(KernelError),
    Port(PortError),
    Lint(Vec<LintViolation>),
}

impl fmt::Display for SdkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Kernel(err) => write!(f, "{err}"),
            Self::Port(err) => write!(f, "{err}"),
            Self::Lint(violations) => {
                let joined = violations
                    .iter()
                    .map(|v| format!("[{}] {}", v.code, v.message))
                    .collect::<Vec<_>>()
                    .join("; ");
                write!(f, "compliance lint failed: {joined}")
            }
        }
    }
}

impl std::error::Error for SdkError {}

impl From<KernelError> for SdkError {
    fn from(value: KernelError) -> Self {
        Self::Kernel(value)
    }
}

impl From<PortError> for SdkError {
    fn from(value: PortError) -> Self {
        Self::Port(value)
    }
}

/// High-level orchestration entry points composed over [`glyphgen_ports`] traits.
pub struct GlyphGenSdk;

impl GlyphGenSdk {
    /// Projects a variant from [`CareerGraph`] and validates both ATS and privacy invariants.
    pub fn validate_variant(
        graph: &CareerGraph,
        variant_id: &str,
        style: &StyleConfig,
        policy: PrivacyPolicy,
        secret_overlay: Option<&SecretContact>,
    ) -> Result<ResolvedResume, SdkError> {
        let resume = project_resume(graph, variant_id, style, policy, secret_overlay)?;
        lint_ats(&resume).map_err(SdkError::Lint)?;
        lint_privacy(&resume, policy).map_err(SdkError::Lint)?;
        Ok(resume)
    }

    /// Renders a validated [`ResolvedResume`] and enforces its post-render verification gate.
    pub fn render_and_verify(
        resume: &ResolvedResume,
        renderer: &dyn DocumentRenderer,
        verifier: &dyn ArtifactVerifier,
    ) -> Result<(Vec<u8>, VerificationReport), SdkError> {
        lint_ats(resume).map_err(SdkError::Lint)?;
        lint_privacy(resume, resume.policy).map_err(SdkError::Lint)?;
        let bytes = renderer.render(resume)?;
        let report = verifier.verify(resume, &bytes)?;
        Ok((bytes, report))
    }

    /// Runs quarantined LLM extraction over unstructured text, verifies evidence quotes,
    /// and commits `NodeStatus::Proposed` nodes with `EvidencedBy` edges to `store`.
    pub fn ingest_unstructured(
        store: &dyn GraphStore,
        llm: &dyn LlmPort,
        raw_text: &str,
        source_id: &str,
        source_hash: &str,
    ) -> Result<ValidatedIngestion, SdkError> {
        let graph = store.load_graph()?;
        let existing_ids: Vec<&str> = graph.nodes.keys().map(|id| id.0.as_str()).collect();
        let prompt = build_extraction_prompt(raw_text, &existing_ids);
        let raw_json = llm.complete(&prompt)?;
        let validated =
            validate_extraction_proposal(raw_text, source_id, source_hash, &graph, &raw_json)?;

        let mut nodes = Vec::with_capacity(1 + validated.nodes.len());
        nodes.push(validated.source_node.clone());
        nodes.extend(validated.nodes.iter().cloned());
        store.commit_mutation(
            &nodes,
            &validated.edges,
            &format!("llm ingest from {source_id}"),
        )?;
        Ok(validated)
    }

    /// Runs quarantined LLM role sequencing over verified graph nodes and commits a `VariantSpec`.
    pub fn sequence_for_jd(
        store: &dyn GraphStore,
        llm: &dyn LlmPort,
        job_description: &str,
    ) -> Result<SequencingPlan, SdkError> {
        let graph = store.load_graph()?;
        let prompt = build_sequencing_prompt(job_description, &graph);
        let raw_json = llm.complete(&prompt)?;
        let plan = validate_sequencing_plan(&graph, &raw_json)?;
        let (variant_node, edges) = sequencing_plan_to_graph_mutation(&plan);
        store.commit_mutation(
            &[variant_node],
            &edges,
            &format!("llm sequence variant {}", plan.variant_id),
        )?;
        Ok(plan)
    }
}

#[cfg(all(
    test,
    feature = "sqlite",
    feature = "llm",
    feature = "pdf",
    feature = "docx"
))]
mod tests {
    use glyphgen_kernel::graph::{CareerGraph, NodeStatus};
    use glyphgen_llm_fake::FakeLlm;
    use glyphgen_render_docx::{DocxRenderer, DocxVerifier};
    use glyphgen_render_pdf::{PdfRenderer, PdfVerifier};
    use glyphgen_store_sqlite::SqliteGraphStore;

    use super::*;

    #[test]
    fn end_to_end_ingest_sequence_and_dual_render_with_zero_llm_spend() {
        let store = SqliteGraphStore::open_in_memory().unwrap();
        store.init_schema().unwrap();
        let fixture = CareerGraph::synthetic_fixture();
        let nodes: Vec<_> = fixture.nodes.values().cloned().collect();
        let edges: Vec<_> = fixture.edges.values().cloned().collect();
        store.commit_mutation(&nodes, &edges, "seed").unwrap();

        let ingest_json = r#"{
            "nodes": [{
                "id": "ach:ebpf-probe",
                "title": "eBPF TCP latency probe",
                "body": "Built an eBPF TCP retransmit probe reducing P99 tail diagnosis time by 60%.",
                "privacy": "public",
                "payload": {
                    "kind": "achievement",
                    "text": "Built an eBPF TCP retransmit probe reducing P99 tail diagnosis time by 60%.",
                    "metric": "60% faster diagnosis"
                },
                "evidence_quote": "eBPF TCP retransmit probe reducing P99 tail diagnosis time by 60%"
            }],
            "edges": [{
                "id": "e:deliv:ebpf",
                "kind": "delivered",
                "from": "role:northstar-sre",
                "to": "ach:ebpf-probe",
                "rank": 2
            }]
        }"#;
        let sequence_json = r#"{
            "variant_id": "o11y-focused",
            "headline": "Observability & Linux Telemetry Engineer",
            "summary": "Platform engineer building low-overhead Rust OpenTelemetry collectors and SLO alerting.",
            "section_order": ["SUMMARY", "EXPERIENCE", "PROJECTS", "TECHNICAL SKILLS", "EDUCATION"],
            "selections": [
                {"node_id": "role:northstar-sre", "section": "EXPERIENCE", "rank": 0},
                {"node_id": "ach:otel-pipeline", "section": "EXPERIENCE", "rank": 0},
                {"node_id": "ach:slo-alerts", "section": "EXPERIENCE", "rank": 1},
                {"node_id": "project:pulse-collector", "section": "PROJECTS", "rank": 0},
                {"node_id": "ach:proj-pulse", "section": "PROJECTS", "rank": 0},
                {"node_id": "skill:systems", "section": "TECHNICAL SKILLS", "rank": 0},
                {"node_id": "skill:o11y", "section": "TECHNICAL SKILLS", "rank": 1},
                {"node_id": "cred:bs-cs", "section": "EDUCATION", "rank": 0}
            ]
        }"#;

        let fake_llm = FakeLlm::with_responses(vec![
            ingest_json.to_owned(),
            sequence_json.to_owned(),
        ]);

        let raw_notes = "Notes: Built an eBPF TCP retransmit probe reducing P99 tail diagnosis time by 60% in Q1.";
        let ingested = GlyphGenSdk::ingest_unstructured(
            &store,
            &fake_llm,
            raw_notes,
            "src:q1-notes",
            "cafebabe",
        )
        .unwrap();
        assert_eq!(ingested.nodes[0].status, NodeStatus::Proposed);

        let plan =
            GlyphGenSdk::sequence_for_jd(&store, &fake_llm, "Looking for Rust OpenTelemetry SRE")
                .unwrap();
        assert_eq!(plan.variant_id, "o11y-focused");

        let graph = store.load_graph().unwrap();
        let resume = GlyphGenSdk::validate_variant(
            &graph,
            "o11y-focused",
            &StyleConfig::default(),
            PrivacyPolicy::Public,
            None,
        )
        .unwrap();

        let (pdf_bytes, pdf_report) =
            GlyphGenSdk::render_and_verify(&resume, &PdfRenderer::new(), &PdfVerifier::new())
                .unwrap();
        assert_eq!(pdf_report.page_count, Some(1));
        assert!(pdf_bytes.starts_with(b"%PDF-"));

        let (_docx_bytes, docx_report) =
            GlyphGenSdk::render_and_verify(&resume, &DocxRenderer::new(), &DocxVerifier::new())
                .unwrap();
        assert!(docx_report.checks_passed.contains(&"linear_document_xml_order".to_owned()));
    }
}
