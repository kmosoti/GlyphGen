#![forbid(unsafe_code)]

//! Pure-Rust workspace verification (`cargo xtask check`):
//! 1. Enforces inward-only hexagonal dependency invariants from Cargo manifests.
//! 2. Runs `cargo clippy --workspace --all-targets -- -D warnings`.
//! 3. Runs `cargo test --workspace`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Deserialize)]
struct RootManifest {
    workspace: WorkspaceTable,
}

#[derive(Deserialize)]
struct WorkspaceTable {
    members: Vec<String>,
}

#[derive(Deserialize)]
struct CrateManifest {
    package: PackageTable,
    #[serde(default)]
    dependencies: BTreeMap<String, toml::Value>,
    #[serde(default, rename = "dev-dependencies")]
    dev_dependencies: BTreeMap<String, toml::Value>,
}

#[derive(Deserialize)]
struct PackageTable {
    name: String,
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives directly under workspace root")
        .to_path_buf()
}

fn check_hexagonal_boundaries(root: &Path) -> Result<()> {
    let root_toml = fs::read_to_string(root.join("Cargo.toml"))?;
    let parsed_root: RootManifest = toml::from_str(&root_toml)?;

    for member in &parsed_root.workspace.members {
        let manifest_path = root.join(member).join("Cargo.toml");
        let raw = fs::read_to_string(&manifest_path)
            .with_context(|| format!("read {}", manifest_path.display()))?;
        let crate_manifest: CrateManifest = toml::from_str(&raw)?;
        let pkg = crate_manifest.package.name.as_str();

        let deps: BTreeSet<&str> = crate_manifest
            .dependencies
            .keys()
            .chain(crate_manifest.dev_dependencies.keys())
            .map(String::as_str)
            .collect();

        if deps.contains("xtask") {
            bail!("{pkg} must not depend on xtask");
        }

        if pkg == "glyphgen-kernel" {
            let allowed = ["serde", "serde_json"];
            for dep in &deps {
                if !allowed.contains(dep) {
                    bail!("sans-I/O kernel dependency violation: {pkg} depends on {dep}");
                }
            }
        } else if pkg == "glyphgen-ports" {
            for dep in &deps {
                if *dep != "glyphgen-kernel" {
                    bail!("ports layer dependency violation: {pkg} depends on {dep}");
                }
            }
        } else if member.starts_with("adapters/") {
            for dep in &deps {
                if dep.starts_with("glyphgen-")
                    && *dep != "glyphgen-kernel"
                    && *dep != "glyphgen-ports"
                {
                    bail!(
                        "lateral or outward adapter dependency violation: {pkg} ({member}) depends on {dep}"
                    );
                }
            }
        }
    }

    println!(
        "hexagonal boundary check passed ({} workspace members)",
        parsed_root.workspace.members.len()
    );
    Ok(())
}

fn run_cargo(root: &Path, args: &[&str]) -> Result<()> {
    let status = Command::new("cargo")
        .args(args)
        .current_dir(root)
        .status()
        .with_context(|| format!("failed to invoke cargo {}", args.join(" ")))?;
    if !status.success() {
        bail!("cargo {} exited with status {status}", args.join(" "));
    }
    Ok(())
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let sub = args.next().unwrap_or_else(|| "check".to_owned());
    if sub != "check" {
        bail!("unknown xtask subcommand '{sub}' (supported: check)");
    }

    let root = workspace_root();
    check_hexagonal_boundaries(&root)?;
    run_cargo(
        &root,
        &["clippy", "--workspace", "--all-targets", "--", "-D", "warnings"],
    )?;
    run_cargo(&root, &["test", "--workspace"])?;
    Ok(())
}
