#![forbid(unsafe_code)]

//! Deterministic pure-Rust PDF backend (`embedded-typst` + `typst` + `typst-pdf`)
//! with embedded OFL `Liberation Sans` fonts and an in-memory page-count & linear-order gate.

use std::sync::Arc;

use embedded_typst::{EmbeddedWorld, Fonts};
use glyphgen_kernel::resume::{Density, FontFamily, OutputFormat, PageSize, ResolvedResume};
use glyphgen_ports::{ArtifactVerifier, DocumentRenderer, FontPackPort, PortError, VerificationReport};
use typst::foundations::Smart;
use typst::layout::{Frame, FrameItem};
use typst::syntax::VirtualPath;
use typst_layout::PagedDocument;
use typst_pdf::PdfOptions;

/// Embedded OFL font blobs (`Liberation Sans` regular, bold, italic, bold-italic).
pub struct EmbeddedFontPack;

impl FontPackPort for EmbeddedFontPack {
    fn font_blobs(&self, family: FontFamily) -> Result<Vec<&'static [u8]>, PortError> {
        match family {
            FontFamily::LiberationSans | FontFamily::Carlito => Ok(vec![
                include_bytes!("../fonts/LiberationSans-Regular.ttf"),
                include_bytes!("../fonts/LiberationSans-Bold.ttf"),
                include_bytes!("../fonts/LiberationSans-Italic.ttf"),
                include_bytes!("../fonts/LiberationSans-BoldItalic.ttf"),
            ]),
        }
    }
}

/// Pure-Rust ATS PDF renderer.
pub struct PdfRenderer {
    fonts: Arc<Fonts>,
}

impl Default for PdfRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfRenderer {
    #[must_use]
    pub fn new() -> Self {
        let pack = EmbeddedFontPack;
        let mut builder = Fonts::builder();
        if let Ok(blobs) = pack.font_blobs(FontFamily::LiberationSans) {
            for blob in blobs {
                builder = builder.data(blob);
            }
        }
        Self {
            fonts: Arc::new(builder.build()),
        }
    }

    fn build_typst_source(resume: &ResolvedResume) -> String {
        let paper = match resume.style.page_size {
            PageSize::Letter => "us-letter",
            PageSize::A4 => "a4",
        };
        let (leading_pt, section_gap_pt, entry_gap_pt) = match resume.style.density {
            Density::Compact => (1.25_f32, 7.0_f32, 3.5_f32),
            Density::Standard => (1.35_f32, 10.0_f32, 5.0_f32),
            Density::Spacious => (1.45_f32, 13.0_f32, 7.0_f32),
        };
        let margin = resume.style.margins_in;
        let body_pt = resume.style.body_pt;
        let font_name = "Liberation Sans";

        let mut src = String::new();
        src.push_str(&format!(
            "#set document(title: \"{}\", author: \"{}\", date: none)\n",
            escape_typst_str(&resume.full_name),
            escape_typst_str(&resume.full_name),
        ));
        src.push_str(&format!(
            "#set page(paper: \"{paper}\", margin: {margin}in)\n"
        ));
        src.push_str(&format!(
            "#set text(font: \"{font_name}\", size: {body_pt}pt, lang: \"en\")\n"
        ));
        src.push_str(&format!(
            "#set par(leading: {leading_pt}em, justify: false)\n\n"
        ));

        // Contact block strictly in main document body (never page header/footer).
        let name_pt = body_pt + 6.0;
        let headline_pt = body_pt + 0.5;
        let small_pt = (body_pt - 1.0).max(8.5);

        src.push_str(&format!(
            "#text(size: {name_pt}pt, weight: \"bold\")[{}]\\ \n",
            escape_typst(&resume.full_name)
        ));
        src.push_str(&format!(
            "#text(size: {headline_pt}pt, weight: \"semibold\")[{}]\\ \n",
            escape_typst(&resume.headline)
        ));

        let mut meta = Vec::new();
        if !resume.location.trim().is_empty() {
            meta.push(escape_typst(&resume.location));
        }
        for item in &resume.contact_items {
            if !item.trim().is_empty() {
                meta.push(escape_typst(item));
            }
        }
        if !meta.is_empty() {
            src.push_str(&format!(
                "#text(size: {small_pt}pt)[{}]\n",
                meta.join(" | ")
            ));
        }

        for section in &resume.sections {
            if section.entries.is_empty() {
                continue;
            }
            src.push_str(&format!("\n#v({section_gap_pt}pt)\n"));
            src.push_str(&format!(
                "#text(size: {headline_pt}pt, weight: \"bold\")[{}]\n",
                escape_typst(&section.heading)
            ));
            src.push_str("#v(1pt)\n#line(length: 100%, stroke: 0.6pt)\n#v(3pt)\n");

            for (idx, entry) in section.entries.iter().enumerate() {
                if idx > 0 {
                    src.push_str(&format!("#v({entry_gap_pt}pt)\n"));
                }
                match (&entry.subtitle, &entry.date_range) {
                    (Some(sub), Some(date)) => {
                        src.push_str(&format!(
                            "#text(weight: \"bold\")[{}] #h(1fr) #text(size: {small_pt}pt)[{}]\\ \n",
                            escape_typst(&entry.title),
                            escape_typst(date),
                        ));
                        src.push_str(&format!(
                            "#text(style: \"italic\")[{}]\n\n",
                            escape_typst(sub)
                        ));
                    }
                    (None, Some(date)) => {
                        src.push_str(&format!(
                            "#text(weight: \"bold\")[{}] #h(1fr) #text(size: {small_pt}pt)[{}]\n\n",
                            escape_typst(&entry.title),
                            escape_typst(date),
                        ));
                    }
                    (Some(sub), None) => {
                        src.push_str(&format!(
                            "#text(weight: \"bold\")[{}]\\ \n#text(style: \"italic\")[{}]\n\n",
                            escape_typst(&entry.title),
                            escape_typst(sub),
                        ));
                    }
                    (None, None) => {
                        src.push_str(&format!("{}\n\n", escape_typst(&entry.title)));
                    }
                }

                for bullet in &entry.bullets {
                    src.push_str(&format!("- {}\n", escape_typst(bullet)));
                }
            }
        }

        src
    }

    fn compile_document(&self, resume: &ResolvedResume) -> Result<PagedDocument, PortError> {
        let source = Self::build_typst_source(resume);
        let main = VirtualPath::new("resume.typ")
            .map_err(|e| PortError::Render(format!("virtual path error: {e}")))?;
        let world = EmbeddedWorld::new(main, source, Arc::clone(&self.fonts))
            .with_creation_timestamp(0);
        let compiled = typst::compile::<PagedDocument>(&world);
        compiled.output.map_err(|errs| {
            let msg = errs
                .iter()
                .map(|e| e.message.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            PortError::Render(format!("typst compilation failed: {msg}"))
        })
    }
}

impl DocumentRenderer for PdfRenderer {
    fn format(&self) -> OutputFormat {
        OutputFormat::Pdf
    }

    fn render(&self, resume: &ResolvedResume) -> Result<Vec<u8>, PortError> {
        let document = self.compile_document(resume)?;
        let pages = document.pages().len();
        let max_pages = usize::from(resume.style.max_pages);
        if pages > max_pages {
            return Err(PortError::Render(format!(
                "PDF page-count gate failed: rendered {pages} page(s), max_pages={max_pages}"
            )));
        }

        let options = PdfOptions {
            creator: Smart::Custom(None),
            timestamp: None,
            tagged: true,
            ..Default::default()
        };
        typst_pdf::pdf(&document, &options).map_err(|errs| {
            let msg = errs
                .iter()
                .map(|e| e.message.as_str())
                .collect::<Vec<_>>()
                .join("; ");
            PortError::Render(format!("typst-pdf export failed: {msg}"))
        })
    }
}

/// Verifies generated PDF bytes and checks page count + linear text extraction order.
pub struct PdfVerifier {
    renderer: PdfRenderer,
}

impl Default for PdfVerifier {
    fn default() -> Self {
        Self::new()
    }
}

impl PdfVerifier {
    #[must_use]
    pub fn new() -> Self {
        Self {
            renderer: PdfRenderer::new(),
        }
    }
}

impl ArtifactVerifier for PdfVerifier {
    fn format(&self) -> OutputFormat {
        OutputFormat::Pdf
    }

    fn verify(
        &self,
        resume: &ResolvedResume,
        bytes: &[u8],
    ) -> Result<VerificationReport, PortError> {
        if !bytes.starts_with(b"%PDF-") {
            return Err(PortError::Verification(
                "output does not start with %PDF- magic header".into(),
            ));
        }

        let document = self.renderer.compile_document(resume)?;
        let pages = document.pages().len();
        let max_pages = usize::from(resume.style.max_pages);
        if pages > max_pages {
            return Err(PortError::Verification(format!(
                "PDF exceeds max_pages={max_pages} (actual={pages})"
            )));
        }

        let mut extracted = String::new();
        for page in document.pages() {
            collect_frame_text(&page.frame, &mut extracted);
        }
        let compact_extracted = strip_ws(&extracted);

        let mut cursor = 0usize;
        for expected in resume.linear_strings() {
            let needle = strip_ws(&expected);
            if needle.is_empty() {
                continue;
            }
            let Some(rel_pos) = compact_extracted[cursor..].find(&needle) else {
                return Err(PortError::Verification(format!(
                    "PDF linear text gate missing or out-of-order string: {expected}"
                )));
            };
            cursor += rel_pos + needle.len();
        }

        Ok(VerificationReport {
            format: OutputFormat::Pdf,
            page_count: Some(pages),
            checks_passed: vec![
                "pdf_magic_header".into(),
                format!("page_count<={max_pages} (actual={pages})"),
                "linear_frame_text_order".into(),
            ],
        })
    }
}

fn collect_frame_text(frame: &Frame, out: &mut String) {
    for (_, item) in frame.items() {
        match item {
            FrameItem::Text(text_item) => {
                out.push_str(text_item.text.as_str());
                out.push(' ');
            }
            FrameItem::Group(group) => collect_frame_text(&group.frame, out),
            _ => {}
        }
    }
}

fn strip_ws(input: &str) -> String {
    input.chars().filter(|c| !c.is_whitespace()).collect()
}

fn escape_typst(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '\\' | '#' | '[' | ']' | '$' | '*' | '_' | '<' | '>' | '@' | '`' | '"' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    out
}

fn escape_typst_str(input: &str) -> String {
    input.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use glyphgen_kernel::graph::CareerGraph;
    use glyphgen_kernel::resume::{PrivacyPolicy, StyleConfig, project_resume};

    use super::*;

    #[test]
    fn renders_synthetic_resume_to_single_page_pdf_and_verifies_order() {
        let graph = CareerGraph::synthetic_fixture();
        let resume = project_resume(
            &graph,
            "platform-sre",
            &StyleConfig::default(),
            PrivacyPolicy::Public,
            None,
        )
        .unwrap();

        let renderer = PdfRenderer::new();
        let bytes = renderer.render(&resume).unwrap();
        let report = PdfVerifier::new().verify(&resume, &bytes).unwrap();
        assert_eq!(report.page_count, Some(1));
        assert!(bytes.starts_with(b"%PDF-"));
    }

    #[test]
    fn page_count_gate_rejects_overflowing_resume() {
        let graph = CareerGraph::synthetic_fixture();
        let mut resume = project_resume(
            &graph,
            "platform-sre",
            &StyleConfig::default(),
            PrivacyPolicy::Public,
            None,
        )
        .unwrap();

        // Inflate bullets until it overflows 1 page.
        for i in 0..45 {
            resume.sections[1].entries[0].bullets.push(format!(
                "Achievement #{i}: engineered deterministic telemetry ingestion pipeline across Linux nodes."
            ));
        }
        let err = PdfRenderer::new().render(&resume).unwrap_err();
        assert!(matches!(err, PortError::Render(msg) if msg.contains("page-count gate failed")));
    }
}
