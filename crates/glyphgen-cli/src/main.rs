#![forbid(unsafe_code)]

//! Thin CLI composition root (`glyphgen`) over [`glyphgen_sdk`].

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand, ValueEnum};
use glyphgen_kernel::graph::{CareerGraph, NodeStatus};
use glyphgen_kernel::resume::{DateFormat, OutputFormat, PrivacyPolicy, SecretContact, StyleConfig};
use glyphgen_ports::{GraphStore, PortError, SecretOverlayPort};
use glyphgen_sdk::GlyphGenSdk;
use glyphgen_sdk::llm_openai_compat::OpenAiCompatLlm;
use glyphgen_sdk::render_docx::{DocxRenderer, DocxVerifier};
use glyphgen_sdk::render_pdf::{PdfRenderer, PdfVerifier};
use glyphgen_sdk::store_sqlite::SqliteGraphStore;
use serde::Deserialize;

#[derive(Parser)]
#[command(name = "glyphgen", about = "Sans-I/O hexagonal career-graph & ATS resume compiler")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Initialize SQLite career-graph database (optionally seeding synthetic fixture).
    Init {
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        seed_synthetic: bool,
    },
    /// Ingest unstructured notes/resume via a quarantined OpenAI-compatible LLM endpoint.
    Ingest {
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        input: PathBuf,
        #[arg(long)]
        source_id: String,
        #[arg(long, default_value = "http://127.0.0.1:11434/v1")]
        endpoint: String,
        #[arg(long, default_value = "qwen2.5:7b-instruct")]
        model: String,
        #[arg(long)]
        api_key_env: Option<String>,
    },
    /// Query, search, inspect lineage, or verify nodes in the SQLite career graph.
    Graph {
        #[arg(long)]
        db: PathBuf,
        #[command(subcommand)]
        action: GraphAction,
    },
    /// Sequence a role-tailored VariantSpec from a job description via LLM.
    Sequence {
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        jd: PathBuf,
        #[arg(long, default_value = "http://127.0.0.1:11434/v1")]
        endpoint: String,
        #[arg(long, default_value = "qwen2.5:7b-instruct")]
        model: String,
        #[arg(long)]
        api_key_env: Option<String>,
    },
    /// Project a variant into ResolvedResume and run ATS + privacy linters.
    Validate {
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        variant: String,
        #[arg(long, value_enum, default_value_t = CliPolicy::Public)]
        policy: CliPolicy,
        #[arg(long, value_enum, default_value_t = CliDateFormat::MonthYear)]
        date_format: CliDateFormat,
        #[arg(long, default_value_t = 1)]
        max_pages: u8,
        #[arg(long)]
        secrets: Option<PathBuf>,
    },
    /// Build verified PDF and/or DOCX artifacts into `--out-dir`.
    Build {
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        variant: String,
        #[arg(long, default_value = "pdf,docx")]
        format: String,
        #[arg(long, value_enum, default_value_t = CliPolicy::Public)]
        policy: CliPolicy,
        #[arg(long, value_enum, default_value_t = CliDateFormat::MonthYear)]
        date_format: CliDateFormat,
        #[arg(long, default_value_t = 1)]
        max_pages: u8,
        #[arg(long)]
        secrets: Option<PathBuf>,
        #[arg(long, default_value = "dist")]
        out_dir: PathBuf,
    },
    /// Run all validation, rendering, and post-render verification gates in memory.
    Check {
        #[arg(long)]
        db: PathBuf,
        #[arg(long)]
        variant: String,
        #[arg(long, default_value = "pdf,docx")]
        format: String,
        #[arg(long, value_enum, default_value_t = CliPolicy::Public)]
        policy: CliPolicy,
        #[arg(long, value_enum, default_value_t = CliDateFormat::MonthYear)]
        date_format: CliDateFormat,
        #[arg(long, default_value_t = 1)]
        max_pages: u8,
        #[arg(long)]
        secrets: Option<PathBuf>,
    },
}

#[derive(Subcommand)]
enum GraphAction {
    Stats,
    Search { query: String },
    Lineage { node_id: String },
    Verify { node_id: String },
}

#[derive(Clone, Copy, ValueEnum)]
enum CliPolicy {
    Public,
    Recruiter,
    Direct,
}

impl From<CliPolicy> for PrivacyPolicy {
    fn from(value: CliPolicy) -> Self {
        match value {
            CliPolicy::Public => Self::Public,
            CliPolicy::Recruiter => Self::Recruiter,
            CliPolicy::Direct => Self::Direct,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum CliDateFormat {
    Iso,
    MonthYear,
}

impl From<CliDateFormat> for DateFormat {
    fn from(value: CliDateFormat) -> Self {
        match value {
            CliDateFormat::Iso => Self::Iso,
            CliDateFormat::MonthYear => Self::MonthYear,
        }
    }
}

struct TomlSecretOverlay {
    path: Option<PathBuf>,
}

#[derive(Deserialize)]
struct RawSecrets {
    phone: Option<String>,
    location_override: Option<String>,
    email_override: Option<String>,
}

impl SecretOverlayPort for TomlSecretOverlay {
    fn load_secrets(&self) -> std::result::Result<Option<SecretContact>, PortError> {
        let Some(path) = &self.path else {
            return Ok(None);
        };
        let raw = fs::read_to_string(path).map_err(|e| PortError::Io(e.to_string()))?;
        let parsed: RawSecrets =
            toml::from_str(&raw).map_err(|e| PortError::Io(format!("invalid secrets toml: {e}")))?;
        Ok(Some(SecretContact {
            phone: parsed.phone,
            location_override: parsed.location_override,
            email_override: parsed.email_override,
        }))
    }
}

fn parse_formats(raw: &str) -> Result<Vec<OutputFormat>> {
    let mut formats = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "pdf" => formats.push(OutputFormat::Pdf),
            "docx" => formats.push(OutputFormat::Docx),
            other => bail!("unsupported format '{other}' (expected pdf,docx)"),
        }
    }
    if formats.is_empty() {
        bail!("at least one format is required");
    }
    Ok(formats)
}

fn read_api_key(env_name: Option<&str>) -> Option<String> {
    env_name.and_then(|name| std::env::var(name).ok())
}

fn sha256_hex(bytes: &[u8]) -> String {
    // Compact pure-Rust SHA-256 for source artifact provenance hashing.
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let bit_len = (bytes.len() as u64) * 8;
    let mut msg = bytes.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let (chunks, _) = msg.as_chunks::<64>();
    for chunk in chunks {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[4 * i],
                chunk[4 * i + 1],
                chunk[4 * i + 2],
                chunk[4 * i + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        for (slot, val) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(val);
        }
    }
    let mut hex = String::with_capacity(64);
    for word in h {
        hex.push_str(&format!("{word:08x}"));
    }
    hex
}

fn sanitize_filename(raw: &str) -> String {
    raw.chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .collect()
}

fn open_store(db: &Path) -> Result<SqliteGraphStore> {
    if let Some(parent) = db.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).with_context(|| format!("create dir {}", parent.display()))?;
    }
    let store = SqliteGraphStore::open(db)?;
    store.init_schema()?;
    Ok(store)
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.command {
        Command::Init { db, seed_synthetic } => {
            let store = open_store(&db)?;
            if seed_synthetic {
                let fixture = CareerGraph::synthetic_fixture();
                let nodes: Vec<_> = fixture.nodes.values().cloned().collect();
                let edges: Vec<_> = fixture.edges.values().cloned().collect();
                store.commit_mutation(&nodes, &edges, "seed synthetic fixture")?;
                println!(
                    "initialized {} with {} nodes and {} edges",
                    db.display(),
                    nodes.len(),
                    edges.len()
                );
            } else {
                println!("initialized empty schema at {}", db.display());
            }
        }
        Command::Ingest {
            db,
            input,
            source_id,
            endpoint,
            model,
            api_key_env,
        } => {
            let store = open_store(&db)?;
            let raw_text =
                fs::read_to_string(&input).with_context(|| format!("read {}", input.display()))?;
            let hash = sha256_hex(raw_text.as_bytes());
            let llm = OpenAiCompatLlm::new(endpoint, model, read_api_key(api_key_env.as_deref()))?;
            let ingested =
                GlyphGenSdk::ingest_unstructured(&store, &llm, &raw_text, &source_id, &hash)?;
            println!(
                "ingested {} proposed node(s) and {} edge(s) from {}",
                ingested.nodes.len(),
                ingested.edges.len(),
                source_id
            );
        }
        Command::Graph { db, action } => {
            let store = open_store(&db)?;
            match action {
                GraphAction::Stats => {
                    let graph = store.load_graph()?;
                    let verified = graph
                        .nodes
                        .values()
                        .filter(|n| n.status == NodeStatus::Verified)
                        .count();
                    let proposed = graph
                        .nodes
                        .values()
                        .filter(|n| n.status == NodeStatus::Proposed)
                        .count();
                    println!(
                        "nodes={} (verified={}, proposed={}) edges={}",
                        graph.nodes.len(),
                        verified,
                        proposed,
                        graph.edges.len()
                    );
                }
                GraphAction::Search { query } => {
                    let hits = store.search_nodes(&query)?;
                    for node in hits {
                        println!(
                            "{}\t[{}|{}]\t{}",
                            node.id,
                            node.kind().as_str(),
                            node.status.as_str(),
                            node.title
                        );
                    }
                }
                GraphAction::Lineage { node_id } => {
                    let chain = store.lineage(&node_id)?;
                    for id in chain {
                        println!("{id}");
                    }
                }
                GraphAction::Verify { node_id } => {
                    let Some(mut node) = store.get_node(&node_id)? else {
                        bail!("node not found: {node_id}");
                    };
                    node.status = NodeStatus::Verified;
                    store.commit_mutation(&[node], &[], &format!("verify {node_id}"))?;
                    println!("verified {node_id}");
                }
            }
        }
        Command::Sequence {
            db,
            jd,
            endpoint,
            model,
            api_key_env,
        } => {
            let store = open_store(&db)?;
            let jd_text = fs::read_to_string(&jd).with_context(|| format!("read {}", jd.display()))?;
            let llm = OpenAiCompatLlm::new(endpoint, model, read_api_key(api_key_env.as_deref()))?;
            let plan = GlyphGenSdk::sequence_for_jd(&store, &llm, &jd_text)?;
            println!(
                "saved variant '{}' ({} selections)",
                plan.variant_id,
                plan.selections.len()
            );
        }
        Command::Validate {
            db,
            variant,
            policy,
            date_format,
            max_pages,
            secrets,
        } => {
            let store = open_store(&db)?;
            let graph = store.load_graph()?;
            let style = StyleConfig {
                date_format: date_format.into(),
                max_pages,
                ..StyleConfig::default()
            };
            let overlay = TomlSecretOverlay { path: secrets }.load_secrets()?;
            let resume = GlyphGenSdk::validate_variant(
                &graph,
                &variant,
                &style,
                policy.into(),
                overlay.as_ref(),
            )?;
            println!(
                "validated variant '{}' ({} sections, policy={:?})",
                resume.variant_id,
                resume.sections.len(),
                resume.policy
            );
        }
        Command::Build {
            db,
            variant,
            format,
            policy,
            date_format,
            max_pages,
            secrets,
            out_dir,
        } => {
            let store = open_store(&db)?;
            let graph = store.load_graph()?;
            let style = StyleConfig {
                date_format: date_format.into(),
                max_pages,
                ..StyleConfig::default()
            };
            let overlay = TomlSecretOverlay { path: secrets }.load_secrets()?;
            let resume = GlyphGenSdk::validate_variant(
                &graph,
                &variant,
                &style,
                policy.into(),
                overlay.as_ref(),
            )?;
            fs::create_dir_all(&out_dir)?;
            let stem = format!(
                "{}_{}",
                sanitize_filename(&resume.full_name),
                sanitize_filename(&resume.variant_id)
            );
            for fmt in parse_formats(&format)? {
                let (bytes, report) = match fmt {
                    OutputFormat::Pdf => GlyphGenSdk::render_and_verify(
                        &resume,
                        &PdfRenderer::new(),
                        &PdfVerifier::new(),
                    )?,
                    OutputFormat::Docx => GlyphGenSdk::render_and_verify(
                        &resume,
                        &DocxRenderer::new(),
                        &DocxVerifier::new(),
                    )?,
                };
                let out_path = out_dir.join(format!("{stem}.{}", fmt.extension()));
                fs::write(&out_path, bytes)?;
                println!(
                    "built {} (checks: {})",
                    out_path.display(),
                    report.checks_passed.join(", ")
                );
            }
        }
        Command::Check {
            db,
            variant,
            format,
            policy,
            date_format,
            max_pages,
            secrets,
        } => {
            let store = open_store(&db)?;
            let graph = store.load_graph()?;
            let style = StyleConfig {
                date_format: date_format.into(),
                max_pages,
                ..StyleConfig::default()
            };
            let overlay = TomlSecretOverlay { path: secrets }.load_secrets()?;
            let resume = GlyphGenSdk::validate_variant(
                &graph,
                &variant,
                &style,
                policy.into(),
                overlay.as_ref(),
            )?;
            for fmt in parse_formats(&format)? {
                let (_bytes, report) = match fmt {
                    OutputFormat::Pdf => GlyphGenSdk::render_and_verify(
                        &resume,
                        &PdfRenderer::new(),
                        &PdfVerifier::new(),
                    )?,
                    OutputFormat::Docx => GlyphGenSdk::render_and_verify(
                        &resume,
                        &DocxRenderer::new(),
                        &DocxVerifier::new(),
                    )?,
                };
                println!(
                    "check {:?} passed: {}",
                    report.format,
                    report.checks_passed.join(", ")
                );
            }
        }
    }
    Ok(())
}
