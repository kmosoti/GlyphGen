#![forbid(unsafe_code)]

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::KernelError;
use crate::resume::DateFormat;

/// Stable identifier for a node in the canonical career graph.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NodeId(pub String);

impl fmt::Display for NodeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Stable identifier for an edge in the canonical career graph.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct EdgeId(pub String);

impl fmt::Display for EdgeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Minimum visibility tier required before a node may appear in an output artifact.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default,
)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyTier {
    #[default]
    Public = 0,
    Recruiter = 1,
    Direct = 2,
}

impl PrivacyTier {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Public => "public",
            Self::Recruiter => "recruiter",
            Self::Direct => "direct",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, KernelError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "public" => Ok(Self::Public),
            "recruiter" => Ok(Self::Recruiter),
            "direct" => Ok(Self::Direct),
            other => Err(KernelError::InvalidProposal(format!(
                "unknown privacy tier: {other}"
            ))),
        }
    }
}

/// Verification lifecycle state for a career-graph node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum NodeStatus {
    #[default]
    Proposed,
    Verified,
    Archived,
}

impl NodeStatus {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Proposed => "proposed",
            Self::Verified => "verified",
            Self::Archived => "archived",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, KernelError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "proposed" => Ok(Self::Proposed),
            "verified" => Ok(Self::Verified),
            "archived" => Ok(Self::Archived),
            other => Err(KernelError::InvalidProposal(format!(
                "unknown node status: {other}"
            ))),
        }
    }
}

/// Discriminant for [`GraphNode`] payloads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Identity,
    ContactChannel,
    Organization,
    Role,
    Project,
    Achievement,
    Skill,
    Credential,
    SourceArtifact,
    VariantSpec,
}

impl NodeKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Identity => "identity",
            Self::ContactChannel => "contact_channel",
            Self::Organization => "organization",
            Self::Role => "role",
            Self::Project => "project",
            Self::Achievement => "achievement",
            Self::Skill => "skill",
            Self::Credential => "credential",
            Self::SourceArtifact => "source_artifact",
            Self::VariantSpec => "variant_spec",
        }
    }
}

/// Directed relationship kinds in [`CareerGraph`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    WorkedAt,
    Delivered,
    DemonstratesSkill,
    UsedInProject,
    EvidencedBy,
    Supersedes,
    SelectedForVariant,
}

impl EdgeKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::WorkedAt => "worked_at",
            Self::Delivered => "delivered",
            Self::DemonstratesSkill => "demonstrates_skill",
            Self::UsedInProject => "used_in_project",
            Self::EvidencedBy => "evidenced_by",
            Self::Supersedes => "supersedes",
            Self::SelectedForVariant => "selected_for_variant",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, KernelError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "worked_at" => Ok(Self::WorkedAt),
            "delivered" => Ok(Self::Delivered),
            "demonstrates_skill" => Ok(Self::DemonstratesSkill),
            "used_in_project" => Ok(Self::UsedInProject),
            "evidenced_by" => Ok(Self::EvidencedBy),
            "supersedes" => Ok(Self::Supersedes),
            "selected_for_variant" => Ok(Self::SelectedForVariant),
            other => Err(KernelError::InvalidProposal(format!(
                "unknown edge kind: {other}"
            ))),
        }
    }
}

/// Validated `YYYY-MM` year-month value stored canonically as ISO 8601.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct IsoYearMonth {
    pub year: u16,
    pub month: u8,
}

impl IsoYearMonth {
    pub fn new(year: u16, month: u8) -> Result<Self, KernelError> {
        if !(1900..=2100).contains(&year) || !(1..=12).contains(&month) {
            return Err(KernelError::InvalidDate(format!("{year:04}-{month:02}")));
        }
        Ok(Self { year, month })
    }

    pub fn parse(raw: &str) -> Result<Self, KernelError> {
        let trimmed = raw.trim();
        let Some((y, m)) = trimmed.split_once('-') else {
            return Err(KernelError::InvalidDate(trimmed.to_owned()));
        };
        if y.len() != 4 || m.len() != 2 {
            return Err(KernelError::InvalidDate(trimmed.to_owned()));
        }
        let year = y
            .parse::<u16>()
            .map_err(|_| KernelError::InvalidDate(trimmed.to_owned()))?;
        let month = m
            .parse::<u8>()
            .map_err(|_| KernelError::InvalidDate(trimmed.to_owned()))?;
        Self::new(year, month)
    }

    #[must_use]
    pub fn format(self, format: DateFormat) -> String {
        match format {
            DateFormat::Iso => format!("{:04}-{:02}", self.year, self.month),
            DateFormat::MonthYear => {
                const MONTHS: [&str; 12] = [
                    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov",
                    "Dec",
                ];
                let idx = usize::from(self.month.saturating_sub(1)).min(11);
                format!("{} {:04}", MONTHS[idx], self.year)
            }
        }
    }
}

impl fmt::Display for IsoYearMonth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}", self.year, self.month)
    }
}

/// Typed node payload stored inside [`GraphNode`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodePayload {
    Identity {
        full_name: String,
        location: String,
    },
    ContactChannel {
        channel_type: String,
        label: String,
        value: String,
    },
    Organization {
        name: String,
        location: String,
    },
    Role {
        title: String,
        location: String,
        start_date: IsoYearMonth,
        end_date: Option<IsoYearMonth>,
    },
    Project {
        name: String,
        repo_url: Option<String>,
        tagline: String,
        start_date: Option<IsoYearMonth>,
        end_date: Option<IsoYearMonth>,
    },
    Achievement {
        text: String,
        metric: Option<String>,
    },
    Skill {
        category: String,
        items: Vec<String>,
    },
    Credential {
        institution: String,
        title: String,
        credential_kind: String,
        date: IsoYearMonth,
        location: Option<String>,
    },
    SourceArtifact {
        label: String,
        sha256_hex: String,
        excerpt: String,
    },
    VariantSpec {
        variant_id: String,
        headline: String,
        summary: String,
        section_order: Vec<String>,
    },
}

/// Node in [`CareerGraph`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: NodeId,
    pub status: NodeStatus,
    pub privacy: PrivacyTier,
    pub title: String,
    pub body: String,
    pub payload: NodePayload,
}

impl GraphNode {
    #[must_use]
    pub const fn kind(&self) -> NodeKind {
        match &self.payload {
            NodePayload::Identity { .. } => NodeKind::Identity,
            NodePayload::ContactChannel { .. } => NodeKind::ContactChannel,
            NodePayload::Organization { .. } => NodeKind::Organization,
            NodePayload::Role { .. } => NodeKind::Role,
            NodePayload::Project { .. } => NodeKind::Project,
            NodePayload::Achievement { .. } => NodeKind::Achievement,
            NodePayload::Skill { .. } => NodeKind::Skill,
            NodePayload::Credential { .. } => NodeKind::Credential,
            NodePayload::SourceArtifact { .. } => NodeKind::SourceArtifact,
            NodePayload::VariantSpec { .. } => NodeKind::VariantSpec,
        }
    }
}

/// Directed edge in [`CareerGraph`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub id: EdgeId,
    pub kind: EdgeKind,
    pub from: NodeId,
    pub to: NodeId,
    pub rank: i32,
    pub note: Option<String>,
}

/// Pure sans-I/O canonical career graph.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CareerGraph {
    pub nodes: BTreeMap<NodeId, GraphNode>,
    pub edges: BTreeMap<EdgeId, GraphEdge>,
}

impl CareerGraph {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Validates node invariants and inserts or rejects duplicate IDs.
    pub fn insert_node(&mut self, node: GraphNode) -> Result<(), KernelError> {
        if self.nodes.contains_key(&node.id) {
            return Err(KernelError::DuplicateNode(node.id.0));
        }
        Self::validate_node(&node)?;
        self.nodes.insert(node.id.clone(), node);
        Ok(())
    }

    /// Validates node invariants and inserts or replaces by ID.
    pub fn upsert_node(&mut self, node: GraphNode) -> Result<(), KernelError> {
        Self::validate_node(&node)?;
        self.nodes.insert(node.id.clone(), node);
        Ok(())
    }

    fn validate_node(node: &GraphNode) -> Result<(), KernelError> {
        match &node.payload {
            NodePayload::Role {
                start_date,
                end_date: Some(end),
                ..
            } if start_date > end => {
                return Err(KernelError::InvalidDateRange {
                    node_id: node.id.0.clone(),
                    start: start_date.to_string(),
                    end: end.to_string(),
                });
            }
            NodePayload::Project {
                start_date: Some(start),
                end_date: Some(end),
                ..
            } if start > end => {
                return Err(KernelError::InvalidDateRange {
                    node_id: node.id.0.clone(),
                    start: start.to_string(),
                    end: end.to_string(),
                });
            }
            _ => {}
        }
        Ok(())
    }

    /// Validates endpoints and `Supersedes` acyclicity, then inserts edge.
    pub fn insert_edge(&mut self, edge: GraphEdge) -> Result<(), KernelError> {
        if self.edges.contains_key(&edge.id) {
            return Err(KernelError::DuplicateEdge(edge.id.0));
        }
        self.validate_edge(&edge)?;
        self.edges.insert(edge.id.clone(), edge);
        Ok(())
    }

    /// Validates endpoints and `Supersedes` acyclicity, then upserts edge.
    pub fn upsert_edge(&mut self, edge: GraphEdge) -> Result<(), KernelError> {
        self.validate_edge(&edge)?;
        self.edges.insert(edge.id.clone(), edge);
        Ok(())
    }

    fn validate_edge(&self, edge: &GraphEdge) -> Result<(), KernelError> {
        if !self.nodes.contains_key(&edge.from) {
            return Err(KernelError::MissingNode(edge.from.0.clone()));
        }
        if !self.nodes.contains_key(&edge.to) {
            return Err(KernelError::MissingNode(edge.to.0.clone()));
        }
        if edge.kind == EdgeKind::Supersedes && self.would_create_cycle(edge) {
            return Err(KernelError::CycleDetected {
                kind: edge.kind.as_str(),
                edge_id: edge.id.0.clone(),
            });
        }
        Ok(())
    }

    /// Checks whether adding `candidate` (`from -> to`) makes `Supersedes` cyclic.
    /// Complexity: O(|V| + |E|).
    fn would_create_cycle(&self, candidate: &GraphEdge) -> bool {
        if candidate.from == candidate.to {
            return true;
        }
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        queue.push_back(candidate.to.clone());
        while let Some(current) = queue.pop_front() {
            if current == candidate.from {
                return true;
            }
            if !visited.insert(current.clone()) {
                continue;
            }
            for edge in self.edges.values() {
                if edge.kind == EdgeKind::Supersedes && edge.from == current {
                    queue.push_back(edge.to.clone());
                }
            }
        }
        false
    }

    /// Returns all incoming or outgoing edges of a given kind.
    pub fn edges_from<'a>(
        &'a self,
        from: &'a NodeId,
        kind: EdgeKind,
    ) -> impl Iterator<Item = &'a GraphEdge> {
        self.edges
            .values()
            .filter(move |edge| &edge.from == from && edge.kind == kind)
    }

    pub fn edges_to<'a>(
        &'a self,
        to: &'a NodeId,
        kind: EdgeKind,
    ) -> impl Iterator<Item = &'a GraphEdge> {
        self.edges
            .values()
            .filter(move |edge| &edge.to == to && edge.kind == kind)
    }

    /// Synthetic zero-PII career graph fixture for offline tests and CI checks.
    #[must_use]
    pub fn synthetic_fixture() -> Self {
        let mut graph = Self::new();
        let nodes = vec![
            GraphNode {
                id: NodeId("identity:alex".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Alex Rivera".into(),
                body: "Alex Rivera, Austin, TX".into(),
                payload: NodePayload::Identity {
                    full_name: "Alex Rivera".into(),
                    location: "Austin, TX".into(),
                },
            },
            GraphNode {
                id: NodeId("contact:web".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Website".into(),
                body: "alexrivera.example.com".into(),
                payload: NodePayload::ContactChannel {
                    channel_type: "website".into(),
                    label: "alexrivera.example.com".into(),
                    value: "https://alexrivera.example.com".into(),
                },
            },
            GraphNode {
                id: NodeId("contact:github".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "GitHub".into(),
                body: "github.com/alexrivera-example".into(),
                payload: NodePayload::ContactChannel {
                    channel_type: "github".into(),
                    label: "github.com/alexrivera-example".into(),
                    value: "https://github.com/alexrivera-example".into(),
                },
            },
            GraphNode {
                id: NodeId("contact:email".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Recruiter,
                title: "Email".into(),
                body: "alex.rivera@example.com".into(),
                payload: NodePayload::ContactChannel {
                    channel_type: "email".into(),
                    label: "alex.rivera@example.com".into(),
                    value: "alex.rivera@example.com".into(),
                },
            },
            GraphNode {
                id: NodeId("contact:phone".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Direct,
                title: "Phone".into(),
                body: "+1-555-019-2834".into(),
                payload: NodePayload::ContactChannel {
                    channel_type: "phone".into(),
                    label: "+1-555-019-2834".into(),
                    value: "+1-555-019-2834".into(),
                },
            },
            GraphNode {
                id: NodeId("org:northstar".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Northstar Telemetry".into(),
                body: "Northstar Telemetry (Austin, TX)".into(),
                payload: NodePayload::Organization {
                    name: "Northstar Telemetry".into(),
                    location: "Austin, TX".into(),
                },
            },
            GraphNode {
                id: NodeId("org:redwood".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Redwood Cloud Systems".into(),
                body: "Redwood Cloud Systems (Remote)".into(),
                payload: NodePayload::Organization {
                    name: "Redwood Cloud Systems".into(),
                    location: "Remote".into(),
                },
            },
            GraphNode {
                id: NodeId("role:northstar-sre".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Senior Platform Observability Engineer".into(),
                body: "Platform observability and OpenTelemetry pipelines".into(),
                payload: NodePayload::Role {
                    title: "Senior Platform Observability Engineer".into(),
                    location: "Austin, TX".into(),
                    start_date: IsoYearMonth { year: 2024, month: 8 },
                    end_date: None,
                },
            },
            GraphNode {
                id: NodeId("role:redwood-infra".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Systems Infrastructure Engineer".into(),
                body: "Linux fleet automation and deterministic deployment".into(),
                payload: NodePayload::Role {
                    title: "Systems Infrastructure Engineer".into(),
                    location: "Remote".into(),
                    start_date: IsoYearMonth { year: 2021, month: 5 },
                    end_date: Some(IsoYearMonth { year: 2024, month: 7 }),
                },
            },
            GraphNode {
                id: NodeId("ach:otel-pipeline".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "OpenTelemetry collector pipeline".into(),
                body: "Built a Rust OpenTelemetry ingestion pipeline cutting tail-sampling latency by 38% across 420 Linux hosts.".into(),
                payload: NodePayload::Achievement {
                    text: "Built a Rust OpenTelemetry ingestion pipeline cutting tail-sampling latency by 38% across 420 Linux hosts.".into(),
                    metric: Some("38% latency reduction".into()),
                },
            },
            GraphNode {
                id: NodeId("ach:slo-alerts".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Automated SLO burn-rate alerting".into(),
                body: "Standardized multi-window SLO burn-rate alerts, reducing pager false positives by 52% during peak deployments.".into(),
                payload: NodePayload::Achievement {
                    text: "Standardized multi-window SLO burn-rate alerts, reducing pager false positives by 52% during peak deployments.".into(),
                    metric: Some("52% fewer false positives".into()),
                },
            },
            GraphNode {
                id: NodeId("ach:fleet-reconcile".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Declarative Linux host reconciler".into(),
                body: "Replaced imperative host bootstrap scripts with a declarative Rust reconciler covering 180 bare-metal nodes.".into(),
                payload: NodePayload::Achievement {
                    text: "Replaced imperative host bootstrap scripts with a declarative Rust reconciler covering 180 bare-metal nodes.".into(),
                    metric: Some("180 nodes reconciled".into()),
                },
            },
            GraphNode {
                id: NodeId("project:pulse-collector".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "PulseCollector".into(),
                body: "Open-source Rust daemon for Linux host metrics and OpenTelemetry span export.".into(),
                payload: NodePayload::Project {
                    name: "PulseCollector".into(),
                    repo_url: Some("https://github.com/alexrivera-example/pulse-collector".into()),
                    tagline: "Rust daemon for Linux host metrics and OpenTelemetry span export.".into(),
                    start_date: Some(IsoYearMonth { year: 2025, month: 1 }),
                    end_date: None,
                },
            },
            GraphNode {
                id: NodeId("ach:proj-pulse".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "PulseCollector memory footprint".into(),
                body: "Sustained 85k spans/sec inside a 42 MiB RSS envelope using zero-copy ring buffers and SQLite WAL checkpoints.".into(),
                payload: NodePayload::Achievement {
                    text: "Sustained 85k spans/sec inside a 42 MiB RSS envelope using zero-copy ring buffers and SQLite WAL checkpoints.".into(),
                    metric: Some("85k spans/sec".into()),
                },
            },
            GraphNode {
                id: NodeId("skill:systems".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Systems & Languages".into(),
                body: "Rust, Python, SQL, Linux (eBPF, systemd), NixOS".into(),
                payload: NodePayload::Skill {
                    category: "Systems & Languages".into(),
                    items: vec![
                        "Rust".into(),
                        "Python".into(),
                        "SQL (SQLite)".into(),
                        "Linux (systemd, cgroups)".into(),
                    ],
                },
            },
            GraphNode {
                id: NodeId("skill:o11y".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Observability & Infrastructure".into(),
                body: "OpenTelemetry, Prometheus, Grafana, Kubernetes, Terraform".into(),
                payload: NodePayload::Skill {
                    category: "Observability & Infrastructure".into(),
                    items: vec![
                        "OpenTelemetry".into(),
                        "Prometheus".into(),
                        "Kubernetes".into(),
                        "Terraform".into(),
                    ],
                },
            },
            GraphNode {
                id: NodeId("cred:bs-cs".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "B.S. in Computer Science".into(),
                body: "State University of Technology".into(),
                payload: NodePayload::Credential {
                    institution: "State University of Technology".into(),
                    title: "B.S. in Computer Science".into(),
                    credential_kind: "education".into(),
                    date: IsoYearMonth { year: 2021, month: 5 },
                    location: Some("Austin, TX".into()),
                },
            },
            GraphNode {
                id: NodeId("cred:cka".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Certified Kubernetes Administrator (CKA)".into(),
                body: "Cloud Native Computing Foundation".into(),
                payload: NodePayload::Credential {
                    institution: "Cloud Native Computing Foundation".into(),
                    title: "Certified Kubernetes Administrator (CKA)".into(),
                    credential_kind: "certification".into(),
                    date: IsoYearMonth { year: 2024, month: 3 },
                    location: None,
                },
            },
            GraphNode {
                id: NodeId("variant:platform-sre".into()),
                status: NodeStatus::Verified,
                privacy: PrivacyTier::Public,
                title: "Platform SRE Variant".into(),
                body: "Platform engineering and observability variant".into(),
                payload: NodePayload::VariantSpec {
                    variant_id: "platform-sre".into(),
                    headline: "Platform & Observability Systems Engineer".into(),
                    summary: "Systems engineer specializing in Rust telemetry pipelines, deterministic Linux infrastructure, and high-signal SLO observability.".into(),
                    section_order: vec![
                        "SUMMARY".into(),
                        "EXPERIENCE".into(),
                        "PROJECTS".into(),
                        "TECHNICAL SKILLS".into(),
                        "EDUCATION".into(),
                        "CERTIFICATIONS".into(),
                    ],
                },
            },
        ];

        for node in nodes {
            let _ = graph.insert_node(node);
        }

        let edges = vec![
            GraphEdge {
                id: EdgeId("e:worked:northstar".into()),
                kind: EdgeKind::WorkedAt,
                from: NodeId("role:northstar-sre".into()),
                to: NodeId("org:northstar".into()),
                rank: 0,
                note: None,
            },
            GraphEdge {
                id: EdgeId("e:worked:redwood".into()),
                kind: EdgeKind::WorkedAt,
                from: NodeId("role:redwood-infra".into()),
                to: NodeId("org:redwood".into()),
                rank: 1,
                note: None,
            },
            GraphEdge {
                id: EdgeId("e:deliv:otel".into()),
                kind: EdgeKind::Delivered,
                from: NodeId("role:northstar-sre".into()),
                to: NodeId("ach:otel-pipeline".into()),
                rank: 0,
                note: None,
            },
            GraphEdge {
                id: EdgeId("e:deliv:slo".into()),
                kind: EdgeKind::Delivered,
                from: NodeId("role:northstar-sre".into()),
                to: NodeId("ach:slo-alerts".into()),
                rank: 1,
                note: None,
            },
            GraphEdge {
                id: EdgeId("e:deliv:reconcile".into()),
                kind: EdgeKind::Delivered,
                from: NodeId("role:redwood-infra".into()),
                to: NodeId("ach:fleet-reconcile".into()),
                rank: 0,
                note: None,
            },
            GraphEdge {
                id: EdgeId("e:deliv:pulse".into()),
                kind: EdgeKind::Delivered,
                from: NodeId("project:pulse-collector".into()),
                to: NodeId("ach:proj-pulse".into()),
                rank: 0,
                note: None,
            },
            GraphEdge {
                id: EdgeId("e:sel:role-northstar".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("role:northstar-sre".into()),
                rank: 0,
                note: Some("EXPERIENCE".into()),
            },
            GraphEdge {
                id: EdgeId("e:sel:ach-otel".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("ach:otel-pipeline".into()),
                rank: 0,
                note: Some("EXPERIENCE".into()),
            },
            GraphEdge {
                id: EdgeId("e:sel:ach-slo".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("ach:slo-alerts".into()),
                rank: 1,
                note: Some("EXPERIENCE".into()),
            },
            GraphEdge {
                id: EdgeId("e:sel:role-redwood".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("role:redwood-infra".into()),
                rank: 1,
                note: Some("EXPERIENCE".into()),
            },
            GraphEdge {
                id: EdgeId("e:sel:ach-reconcile".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("ach:fleet-reconcile".into()),
                rank: 0,
                note: Some("EXPERIENCE".into()),
            },
            GraphEdge {
                id: EdgeId("e:sel:proj-pulse".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("project:pulse-collector".into()),
                rank: 0,
                note: Some("PROJECTS".into()),
            },
            GraphEdge {
                id: EdgeId("e:sel:ach-pulse".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("ach:proj-pulse".into()),
                rank: 0,
                note: Some("PROJECTS".into()),
            },
            GraphEdge {
                id: EdgeId("e:sel:skill-sys".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("skill:systems".into()),
                rank: 0,
                note: Some("TECHNICAL SKILLS".into()),
            },
            GraphEdge {
                id: EdgeId("e:sel:skill-o11y".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("skill:o11y".into()),
                rank: 1,
                note: Some("TECHNICAL SKILLS".into()),
            },
            GraphEdge {
                id: EdgeId("e:sel:cred-bs".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("cred:bs-cs".into()),
                rank: 0,
                note: Some("EDUCATION".into()),
            },
            GraphEdge {
                id: EdgeId("e:sel:cred-cka".into()),
                kind: EdgeKind::SelectedForVariant,
                from: NodeId("variant:platform-sre".into()),
                to: NodeId("cred:cka".into()),
                rank: 0,
                note: Some("CERTIFICATIONS".into()),
            },
        ];

        for edge in edges {
            let _ = graph.insert_edge(edge);
        }

        graph
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_dates_and_ranges() {
        assert!(IsoYearMonth::parse("2024-13").is_err());
        assert!(IsoYearMonth::parse("24-08").is_err());
        assert_eq!(
            IsoYearMonth::parse("2024-08")
                .unwrap()
                .format(DateFormat::MonthYear),
            "Aug 2024"
        );

        let mut graph = CareerGraph::new();
        let bad_role = GraphNode {
            id: NodeId("role:bad".into()),
            status: NodeStatus::Verified,
            privacy: PrivacyTier::Public,
            title: "Bad".into(),
            body: "Bad".into(),
            payload: NodePayload::Role {
                title: "Bad".into(),
                location: "Remote".into(),
                start_date: IsoYearMonth::new(2025, 5).unwrap(),
                end_date: Some(IsoYearMonth::new(2024, 5).unwrap()),
            },
        };
        assert!(matches!(
            graph.insert_node(bad_role),
            Err(KernelError::InvalidDateRange { .. })
        ));
    }

    #[test]
    fn rejects_supersedes_cycle() {
        let mut graph = CareerGraph::new();
        for id in ["ach:a", "ach:b"] {
            graph
                .insert_node(GraphNode {
                    id: NodeId(id.into()),
                    status: NodeStatus::Verified,
                    privacy: PrivacyTier::Public,
                    title: id.into(),
                    body: id.into(),
                    payload: NodePayload::Achievement {
                        text: id.into(),
                        metric: None,
                    },
                })
                .unwrap();
        }
        graph
            .insert_edge(GraphEdge {
                id: EdgeId("e1".into()),
                kind: EdgeKind::Supersedes,
                from: NodeId("ach:a".into()),
                to: NodeId("ach:b".into()),
                rank: 0,
                note: None,
            })
            .unwrap();
        let cycle = GraphEdge {
            id: EdgeId("e2".into()),
            kind: EdgeKind::Supersedes,
            from: NodeId("ach:b".into()),
            to: NodeId("ach:a".into()),
            rank: 0,
            note: None,
        };
        assert!(matches!(
            graph.insert_edge(cycle),
            Err(KernelError::CycleDetected { .. })
        ));
    }
}
