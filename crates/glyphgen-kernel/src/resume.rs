#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::KernelError;
use crate::graph::{
    CareerGraph, EdgeKind, IsoYearMonth, NodeId, NodePayload, NodeStatus, PrivacyTier,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PageSize {
    #[default]
    Letter,
    A4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    #[default]
    Compact,
    Standard,
    Spacious,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum DateFormat {
    Iso,
    #[default]
    MonthYear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FontFamily {
    #[default]
    LiberationSans,
    Carlito,
}

impl FontFamily {
    #[must_use]
    pub const fn typst_name(self) -> &'static str {
        match self {
            Self::LiberationSans => "Liberation Sans",
            Self::Carlito => "Carlito",
        }
    }

    #[must_use]
    pub const fn docx_name(self) -> &'static str {
        match self {
            Self::LiberationSans => "Liberation Sans",
            Self::Carlito => "Carlito",
        }
    }
}

/// Output visibility policy governing contact redaction and fail-closed privacy lints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyPolicy {
    #[default]
    Public,
    Recruiter,
    Direct,
}

impl PrivacyPolicy {
    #[must_use]
    pub const fn max_tier(self) -> PrivacyTier {
        match self {
            Self::Public => PrivacyTier::Public,
            Self::Recruiter => PrivacyTier::Recruiter,
            Self::Direct => PrivacyTier::Direct,
        }
    }

    pub fn parse(raw: &str) -> Result<Self, KernelError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "public" => Ok(Self::Public),
            "recruiter" => Ok(Self::Recruiter),
            "direct" => Ok(Self::Direct),
            other => Err(KernelError::InvalidStyle(format!(
                "unknown privacy policy: {other}"
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    Pdf,
    Docx,
}

impl OutputFormat {
    #[must_use]
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Pdf => "pdf",
            Self::Docx => "docx",
        }
    }
}

/// Layout and ATS configuration resolved alongside [`CareerGraph`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StyleConfig {
    pub page_size: PageSize,
    pub margins_in: f32,
    pub density: Density,
    pub font_family: FontFamily,
    pub body_pt: f32,
    pub date_format: DateFormat,
    pub ats_strict: bool,
    pub max_pages: u8,
}

impl Default for StyleConfig {
    fn default() -> Self {
        Self {
            page_size: PageSize::Letter,
            margins_in: 0.55,
            density: Density::Compact,
            font_family: FontFamily::LiberationSans,
            body_pt: 10.0,
            date_format: DateFormat::MonthYear,
            ats_strict: true,
            max_pages: 1,
        }
    }
}

/// Optional local-only PII overlay applied strictly under [`PrivacyPolicy::Direct`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretContact {
    pub phone: Option<String>,
    pub location_override: Option<String>,
    pub email_override: Option<String>,
}

/// Linear single-column IR consumed identically by PDF and DOCX renderers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedResume {
    pub variant_id: String,
    pub full_name: String,
    pub headline: String,
    pub location: String,
    pub contact_items: Vec<String>,
    pub sections: Vec<ResolvedSection>,
    pub style: StyleConfig,
    pub policy: PrivacyPolicy,
}

impl ResolvedResume {
    /// Returns every non-empty text string in strict linear reading order.
    #[must_use]
    pub fn linear_strings(&self) -> Vec<String> {
        let mut out = vec![self.full_name.clone(), self.headline.clone()];
        let mut meta = vec![self.location.clone()];
        meta.extend(self.contact_items.iter().cloned());
        let meta_line = meta
            .into_iter()
            .filter(|s| !s.trim().is_empty())
            .collect::<Vec<_>>()
            .join(" | ");
        if !meta_line.is_empty() {
            out.push(meta_line);
        }
        for section in &self.sections {
            out.push(section.heading.clone());
            for entry in &section.entries {
                if !entry.title.is_empty() {
                    out.push(entry.title.clone());
                }
                if let Some(date) = &entry.date_range
                    && !date.is_empty()
                {
                    out.push(date.clone());
                }
                if let Some(sub) = &entry.subtitle
                    && !sub.is_empty()
                {
                    out.push(sub.clone());
                }
                for bullet in &entry.bullets {
                    if !bullet.is_empty() {
                        out.push(bullet.clone());
                    }
                }
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedSection {
    pub heading: String,
    pub entries: Vec<ResolvedEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedEntry {
    pub title: String,
    pub subtitle: Option<String>,
    pub date_range: Option<String>,
    pub bullets: Vec<String>,
}

fn format_range(
    start: IsoYearMonth,
    end: Option<IsoYearMonth>,
    date_format: DateFormat,
) -> String {
    let start_s = start.format(date_format);
    let end_s = end.map_or_else(|| "Present".to_owned(), |d| d.format(date_format));
    format!("{start_s} - {end_s}")
}

/// Projects a verified, privacy-filtered [`ResolvedResume`] from [`CareerGraph`].
pub fn project_resume(
    graph: &CareerGraph,
    variant_id: &str,
    style: &StyleConfig,
    policy: PrivacyPolicy,
    secret_overlay: Option<&SecretContact>,
) -> Result<ResolvedResume, KernelError> {
    let (variant_node_id, headline, summary, section_order) = graph
        .nodes
        .values()
        .find_map(|node| match &node.payload {
            NodePayload::VariantSpec {
                variant_id: vid,
                headline,
                summary,
                section_order,
            } if vid == variant_id && node.status == NodeStatus::Verified => Some((
                node.id.clone(),
                headline.clone(),
                summary.clone(),
                section_order.clone(),
            )),
            _ => None,
        })
        .ok_or_else(|| KernelError::VariantNotFound(variant_id.to_owned()))?;

    let (full_name, mut location) = graph
        .nodes
        .values()
        .find_map(|node| match &node.payload {
            NodePayload::Identity {
                full_name,
                location,
            } if node.status == NodeStatus::Verified && node.privacy <= policy.max_tier() => {
                Some((full_name.clone(), location.clone()))
            }
            _ => None,
        })
        .ok_or_else(|| KernelError::InvalidVariant("missing verified Identity node".into()))?;

    let mut contact_items = Vec::new();
    let mut email_present = false;
    for node in graph.nodes.values() {
        if node.status != NodeStatus::Verified || node.privacy > policy.max_tier() {
            continue;
        }
        if let NodePayload::ContactChannel {
            channel_type,
            label,
            ..
        } = &node.payload
        {
            if channel_type.eq_ignore_ascii_case("email") {
                if policy == PrivacyPolicy::Direct
                    && let Some(overlay) = secret_overlay
                    && let Some(email_override) = &overlay.email_override
                {
                    contact_items.push(email_override.clone());
                    email_present = true;
                    continue;
                }
                email_present = true;
            }
            contact_items.push(label.clone());
        }
    }

    if policy == PrivacyPolicy::Direct
        && let Some(overlay) = secret_overlay
    {
        if let Some(loc) = &overlay.location_override {
            location = loc.clone();
        }
        if !email_present
            && let Some(email) = &overlay.email_override
        {
            contact_items.push(email.clone());
        }
        if let Some(phone) = &overlay.phone {
            contact_items.push(phone.clone());
        }
    }

    // Collect variant-selected targets along with explicit rank.
    let mut selected_ranks: BTreeMap<NodeId, i32> = BTreeMap::new();
    for edge in graph.edges_from(&variant_node_id, EdgeKind::SelectedForVariant) {
        if let Some(target) = graph.nodes.get(&edge.to)
            && target.status == NodeStatus::Verified
            && target.privacy <= policy.max_tier()
        {
            selected_ranks.insert(edge.to.clone(), edge.rank);
        }
    }

    let select_bullets = |parent_id: &NodeId| -> Vec<String> {
        let mut bullets = Vec::new();
        for edge in graph.edges_from(parent_id, EdgeKind::Delivered) {
            let Some(&sel_rank) = selected_ranks.get(&edge.to) else {
                continue;
            };
            let Some(ach) = graph.nodes.get(&edge.to) else {
                continue;
            };
            if let NodePayload::Achievement { text, .. } = &ach.payload {
                bullets.push((sel_rank, edge.rank, ach.id.0.clone(), text.clone()));
            }
        }
        bullets.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        bullets.into_iter().map(|b| b.3).collect()
    };

    let mut sections = Vec::new();
    for heading in section_order {
        let normalized = heading.trim().to_ascii_uppercase();
        let entries = match normalized.as_str() {
            "SUMMARY" => {
                if summary.trim().is_empty() {
                    Vec::new()
                } else {
                    vec![ResolvedEntry {
                        title: summary.clone(),
                        subtitle: None,
                        date_range: None,
                        bullets: Vec::new(),
                    }]
                }
            }
            "EXPERIENCE" => {
                let mut roles = Vec::new();
                for (node_id, &rank) in &selected_ranks {
                    let Some(node) = graph.nodes.get(node_id) else {
                        continue;
                    };
                    if let NodePayload::Role {
                        title,
                        location: role_loc,
                        start_date,
                        end_date,
                    } = &node.payload
                    {
                        let org_name = graph
                            .edges_from(node_id, EdgeKind::WorkedAt)
                            .filter_map(|e| graph.nodes.get(&e.to))
                            .find_map(|org| match &org.payload {
                                NodePayload::Organization { name, .. } => Some(name.clone()),
                                _ => None,
                            })
                            .unwrap_or_default();
                        let subtitle = if org_name.is_empty() {
                            Some(role_loc.clone())
                        } else {
                            Some(format!("{org_name} — {role_loc}"))
                        };
                        let bullets = select_bullets(node_id);
                        roles.push((
                            rank,
                            std::cmp::Reverse(*start_date),
                            node_id.0.clone(),
                            ResolvedEntry {
                                title: title.clone(),
                                subtitle,
                                date_range: Some(format_range(
                                    *start_date,
                                    *end_date,
                                    style.date_format,
                                )),
                                bullets,
                            },
                        ));
                    }
                }
                roles.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
                roles.into_iter().map(|r| r.3).collect()
            }
            "PROJECTS" => {
                let mut projects = Vec::new();
                for (node_id, &rank) in &selected_ranks {
                    let Some(node) = graph.nodes.get(node_id) else {
                        continue;
                    };
                    if let NodePayload::Project {
                        name,
                        repo_url,
                        tagline,
                        start_date,
                        end_date,
                    } = &node.payload
                    {
                        let subtitle = match repo_url {
                            Some(url) if !url.trim().is_empty() => Some(format!("{tagline} ({url})")),
                            _ => Some(tagline.clone()),
                        };
                        let date_range =
                            start_date.map(|start| format_range(start, *end_date, style.date_format));
                        let bullets = select_bullets(node_id);
                        projects.push((
                            rank,
                            node_id.0.clone(),
                            ResolvedEntry {
                                title: name.clone(),
                                subtitle,
                                date_range,
                                bullets,
                            },
                        ));
                    }
                }
                projects.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
                projects.into_iter().map(|p| p.2).collect()
            }
            "TECHNICAL SKILLS" => {
                let mut skills = Vec::new();
                for (node_id, &rank) in &selected_ranks {
                    let Some(node) = graph.nodes.get(node_id) else {
                        continue;
                    };
                    if let NodePayload::Skill { category, items } = &node.payload {
                        skills.push((
                            rank,
                            node_id.0.clone(),
                            ResolvedEntry {
                                title: format!("{category}: {}", items.join(", ")),
                                subtitle: None,
                                date_range: None,
                                bullets: Vec::new(),
                            },
                        ));
                    }
                }
                skills.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
                skills.into_iter().map(|s| s.2).collect()
            }
            "EDUCATION" | "CERTIFICATIONS" => {
                let expected_kind = if normalized == "EDUCATION" {
                    "education"
                } else {
                    "certification"
                };
                let mut creds = Vec::new();
                for (node_id, &rank) in &selected_ranks {
                    let Some(node) = graph.nodes.get(node_id) else {
                        continue;
                    };
                    if let NodePayload::Credential {
                        institution,
                        title,
                        credential_kind,
                        date,
                        location: cred_loc,
                    } = &node.payload
                        && credential_kind.eq_ignore_ascii_case(expected_kind)
                    {
                        let subtitle = match cred_loc {
                            Some(loc) if !loc.trim().is_empty() => {
                                Some(format!("{institution} — {loc}"))
                            }
                            _ => Some(institution.clone()),
                        };
                        creds.push((
                            rank,
                            std::cmp::Reverse(*date),
                            node_id.0.clone(),
                            ResolvedEntry {
                                title: title.clone(),
                                subtitle,
                                date_range: Some(date.format(style.date_format)),
                                bullets: Vec::new(),
                            },
                        ));
                    }
                }
                creds.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
                creds.into_iter().map(|c| c.3).collect()
            }
            _ => Vec::new(),
        };

        if !entries.is_empty() || style.ats_strict {
            sections.push(ResolvedSection {
                heading: normalized,
                entries,
            });
        }
    }

    Ok(ResolvedResume {
        variant_id: variant_id.to_owned(),
        full_name,
        headline,
        location,
        contact_items,
        sections,
        style: style.clone(),
        policy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_projection_excludes_recruiter_and_direct_contacts() {
        let graph = CareerGraph::synthetic_fixture();
        let style = StyleConfig::default();

        let public_res =
            project_resume(&graph, "platform-sre", &style, PrivacyPolicy::Public, None).unwrap();
        let joined_public = public_res.contact_items.join(" ");
        assert!(!joined_public.contains('@'));
        assert!(!joined_public.contains("555-019"));

        let direct_overlay = SecretContact {
            phone: Some("+1-555-999-0000".into()),
            location_override: Some("Austin, TX 78701".into()),
            email_override: Some("private-direct@example.com".into()),
        };
        let direct_res = project_resume(
            &graph,
            "platform-sre",
            &style,
            PrivacyPolicy::Direct,
            Some(&direct_overlay),
        )
        .unwrap();
        let joined_direct = direct_res.contact_items.join(" ");
        assert!(joined_direct.contains("private-direct@example.com"));
        assert!(joined_direct.contains("+1-555-999-0000"));
        assert_eq!(direct_res.location, "Austin, TX 78701");
    }
}
