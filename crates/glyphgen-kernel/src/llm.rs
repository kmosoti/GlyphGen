#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

use crate::KernelError;
use crate::graph::{
    CareerGraph, EdgeId, EdgeKind, GraphEdge, GraphNode, IsoYearMonth, NodeId, NodePayload,
    NodeStatus, PrivacyTier,
};

/// Prompt envelope exchanged over [`glyphgen_ports::LlmPort`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LlmPrompt {
    pub system: String,
    pub user: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedNode {
    pub id: String,
    pub title: String,
    pub body: String,
    pub privacy: Option<PrivacyTier>,
    pub payload: NodePayload,
    pub evidence_quote: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProposedEdge {
    pub id: String,
    pub kind: EdgeKind,
    pub from: String,
    pub to: String,
    pub rank: Option<i32>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtractionProposal {
    pub nodes: Vec<ProposedNode>,
    #[serde(default)]
    pub edges: Vec<ProposedEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedIngestion {
    pub source_node: GraphNode,
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RankedSelection {
    pub node_id: String,
    pub section: String,
    pub rank: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SequencingPlan {
    pub variant_id: String,
    pub headline: String,
    pub summary: String,
    pub section_order: Vec<String>,
    pub selections: Vec<RankedSelection>,
}

/// Builds a deterministic extraction prompt for unstructured notes/resumes.
#[must_use]
pub fn build_extraction_prompt(raw_text: &str, existing_node_ids: &[&str]) -> LlmPrompt {
    let system = concat!(
        "You extract structured career facts into strict JSON matching ExtractionProposal: ",
        "{\"nodes\":[{\"id\":string,\"title\":string,\"body\":string,",
        "\"privacy\":\"public\"|\"recruiter\"|\"direct\",\"payload\":{\"kind\":...},",
        "\"evidence_quote\":string}],\"edges\":[{\"id\":string,\"kind\":...,\"from\":string,\"to\":string,\"rank\":number}]}. ",
        "Every node MUST include a verbatim evidence_quote copied from the source text. ",
        "Do not invent metrics or dates."
    )
    .to_owned();
    let existing = existing_node_ids.join(", ");
    let user = format!(
        "Existing node IDs (may be referenced as edge endpoints):\n[{existing}]\n\nSource text:\n{raw_text}"
    );
    LlmPrompt { system, user }
}

fn normalize_ws(input: &str) -> String {
    input
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

/// Validates LLM extraction JSON against the raw source text.
/// Forces `NodeStatus::Proposed` and attaches `SourceArtifact` + `EvidencedBy` provenance.
pub fn validate_extraction_proposal(
    raw_text: &str,
    source_id: &str,
    source_hash: &str,
    graph: &CareerGraph,
    json_payload: &str,
) -> Result<ValidatedIngestion, KernelError> {
    let proposal: ExtractionProposal = serde_json::from_str(json_payload)
        .map_err(|e| KernelError::InvalidProposal(format!("malformed JSON: {e}")))?;

    if proposal.nodes.is_empty() {
        return Err(KernelError::InvalidProposal(
            "extraction proposal returned zero nodes".into(),
        ));
    }

    let normalized_source = normalize_ws(raw_text);
    let source_node = GraphNode {
        id: NodeId(source_id.to_owned()),
        status: NodeStatus::Verified,
        privacy: PrivacyTier::Direct,
        title: format!("Source {source_id}"),
        body: format!("sha256:{source_hash}"),
        payload: NodePayload::SourceArtifact {
            label: source_id.to_owned(),
            sha256_hex: source_hash.to_owned(),
            excerpt: raw_text.chars().take(240).collect(),
        },
    };

    let mut candidate_graph = graph.clone();
    candidate_graph.upsert_node(source_node.clone())?;

    let mut nodes = Vec::with_capacity(proposal.nodes.len());
    let mut edges = Vec::with_capacity(proposal.nodes.len() + proposal.edges.len());

    for (idx, proposed) in proposal.nodes.into_iter().enumerate() {
        let quote = normalize_ws(&proposed.evidence_quote);
        if quote.is_empty() || !normalized_source.contains(&quote) {
            return Err(KernelError::UngroundedEvidence {
                title: proposed.title,
            });
        }
        let node = GraphNode {
            id: NodeId(proposed.id.clone()),
            status: NodeStatus::Proposed,
            privacy: proposed.privacy.unwrap_or(PrivacyTier::Public),
            title: proposed.title,
            body: proposed.body,
            payload: proposed.payload,
        };
        candidate_graph.upsert_node(node.clone())?;
        nodes.push(node);

        let ev_edge = GraphEdge {
            id: EdgeId(format!("e:ev:{source_id}:{idx}")),
            kind: EdgeKind::EvidencedBy,
            from: NodeId(proposed.id),
            to: NodeId(source_id.to_owned()),
            rank: 0,
            note: Some(proposed.evidence_quote),
        };
        candidate_graph.upsert_edge(ev_edge.clone())?;
        edges.push(ev_edge);
    }

    for proposed_edge in proposal.edges {
        let edge = GraphEdge {
            id: EdgeId(proposed_edge.id),
            kind: proposed_edge.kind,
            from: NodeId(proposed_edge.from),
            to: NodeId(proposed_edge.to),
            rank: proposed_edge.rank.unwrap_or(0),
            note: proposed_edge.note,
        };
        candidate_graph.upsert_edge(edge.clone())?;
        edges.push(edge);
    }

    Ok(ValidatedIngestion {
        source_node,
        nodes,
        edges,
    })
}

/// Builds a role-sequencing prompt restricting the LLM to verified node IDs only.
#[must_use]
pub fn build_sequencing_prompt(job_description: &str, graph: &CareerGraph) -> LlmPrompt {
    let system = concat!(
        "You sequence an ATS resume from existing verified node IDs. ",
        "Return strict JSON matching SequencingPlan: ",
        "{\"variant_id\":string,\"headline\":string,\"summary\":string,",
        "\"section_order\":[string],\"selections\":[{\"node_id\":string,\"section\":string,\"rank\":number}]}. ",
        "Only select node_ids listed in the verified catalog. Never invent node IDs."
    )
    .to_owned();

    let mut catalog = String::new();
    for node in graph.nodes.values() {
        if node.status != NodeStatus::Verified {
            continue;
        }
        if matches!(
            node.payload,
            NodePayload::Identity { .. }
                | NodePayload::ContactChannel { .. }
                | NodePayload::SourceArtifact { .. }
                | NodePayload::VariantSpec { .. }
        ) {
            continue;
        }
        catalog.push_str(&format!(
            "- {} [{}]: {} — {}\n",
            node.id.0,
            node.kind().as_str(),
            node.title,
            node.body
        ));
    }

    let user = format!("Verified catalog:\n{catalog}\nTarget job description:\n{job_description}");
    LlmPrompt { system, user }
}

/// Validates that a sequencing plan selects only verified nodes in [`CareerGraph`].
pub fn validate_sequencing_plan(
    graph: &CareerGraph,
    json_payload: &str,
) -> Result<SequencingPlan, KernelError> {
    let plan: SequencingPlan = serde_json::from_str(json_payload)
        .map_err(|e| KernelError::InvalidProposal(format!("malformed sequencing JSON: {e}")))?;

    if plan.variant_id.trim().is_empty() || plan.headline.trim().is_empty() {
        return Err(KernelError::InvalidProposal(
            "variant_id and headline must be non-empty".into(),
        ));
    }
    if plan.selections.is_empty() {
        return Err(KernelError::InvalidProposal(
            "sequencing plan must select at least one node".into(),
        ));
    }

    for sel in &plan.selections {
        let Some(node) = graph.nodes.get(&NodeId(sel.node_id.clone())) else {
            return Err(KernelError::HallucinatedNode(sel.node_id.clone()));
        };
        if node.status != NodeStatus::Verified {
            return Err(KernelError::UnverifiedNode(sel.node_id.clone()));
        }
    }

    Ok(plan)
}

/// Converts a validated [`SequencingPlan`] into a `VariantSpec` node and `SelectedForVariant` edges.
#[must_use]
pub fn sequencing_plan_to_graph_mutation(plan: &SequencingPlan) -> (GraphNode, Vec<GraphEdge>) {
    let variant_node_id = NodeId(format!("variant:{}", plan.variant_id));
    let variant_node = GraphNode {
        id: variant_node_id.clone(),
        status: NodeStatus::Verified,
        privacy: PrivacyTier::Public,
        title: format!("Variant {}", plan.variant_id),
        body: plan.headline.clone(),
        payload: NodePayload::VariantSpec {
            variant_id: plan.variant_id.clone(),
            headline: plan.headline.clone(),
            summary: plan.summary.clone(),
            section_order: plan.section_order.clone(),
        },
    };

    let edges = plan
        .selections
        .iter()
        .enumerate()
        .map(|(idx, sel)| GraphEdge {
            id: EdgeId(format!("e:sel:{}:{idx}", plan.variant_id)),
            kind: EdgeKind::SelectedForVariant,
            from: variant_node_id.clone(),
            to: NodeId(sel.node_id.clone()),
            rank: sel.rank,
            note: Some(sel.section.clone()),
        })
        .collect();

    (variant_node, edges)
}

/// Deterministic helper for tests and simple date parsing checks.
pub fn parse_ym(raw: &str) -> Result<IsoYearMonth, KernelError> {
    IsoYearMonth::parse(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_ungrounded_llm_extraction_and_forces_proposed_status() {
        let graph = CareerGraph::synthetic_fixture();
        let raw = "Led migration of 40 Linux hosts to NixOS in 2025-02.";

        let bad_json = r#"{
            "nodes": [{
                "id": "ach:fake",
                "title": "Fake win",
                "body": "Reduced cost by 90%",
                "payload": {"kind": "achievement", "text": "Reduced cost by 90%", "metric": "90%"},
                "evidence_quote": "Reduced cost by 90%"
            }],
            "edges": []
        }"#;
        assert!(matches!(
            validate_extraction_proposal(raw, "src:1", "deadbeef", &graph, bad_json),
            Err(KernelError::UngroundedEvidence { .. })
        ));

        let good_json = r#"{
            "nodes": [{
                "id": "ach:nixos-mig",
                "title": "NixOS fleet migration",
                "body": "Led migration of 40 Linux hosts to NixOS in 2025-02.",
                "payload": {"kind": "achievement", "text": "Led migration of 40 Linux hosts to NixOS in 2025-02.", "metric": "40 hosts"},
                "evidence_quote": "Led migration of 40 Linux hosts to NixOS"
            }],
            "edges": []
        }"#;
        let validated =
            validate_extraction_proposal(raw, "src:1", "deadbeef", &graph, good_json).unwrap();
        assert_eq!(validated.nodes.len(), 1);
        assert_eq!(validated.nodes[0].status, NodeStatus::Proposed);
        assert_eq!(validated.edges[0].kind, EdgeKind::EvidencedBy);
    }

    #[test]
    fn rejects_hallucinated_node_ids_in_sequencing_plan() {
        let graph = CareerGraph::synthetic_fixture();
        let bad_plan = r#"{
            "variant_id": "custom",
            "headline": "Senior SRE",
            "summary": "Experienced SRE.",
            "section_order": ["SUMMARY", "EXPERIENCE"],
            "selections": [{"node_id": "ach:does-not-exist", "section": "EXPERIENCE", "rank": 0}]
        }"#;
        assert!(matches!(
            validate_sequencing_plan(&graph, bad_plan),
            Err(KernelError::HallucinatedNode(id)) if id == "ach:does-not-exist"
        ));
    }
}
