#![forbid(unsafe_code)]

//! Pure-Rust ATS `.docx` builder (`docx-rs`) and strict OOXML linear-order verifier.

use std::io::{Cursor, Read};

use docx_rs::{
    BorderType, Docx, LineSpacing, PageMargin, Paragraph, ParagraphBorder,
    ParagraphBorderPosition, ParagraphBorders, Run, RunFonts, Tab, TabValueType,
};
use glyphgen_kernel::resume::{Density, OutputFormat, PageSize, ResolvedResume};
use glyphgen_ports::{ArtifactVerifier, DocumentRenderer, PortError, VerificationReport};
use zip::ZipArchive;

/// Pure-Rust ATS-compliant OOXML renderer (single-column, zero tables, zero headers/footers).
pub struct DocxRenderer;

impl DocxRenderer {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Default for DocxRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl DocumentRenderer for DocxRenderer {
    fn format(&self) -> OutputFormat {
        OutputFormat::Docx
    }

    fn render(&self, resume: &ResolvedResume) -> Result<Vec<u8>, PortError> {
        let (page_w, page_h) = match resume.style.page_size {
            PageSize::Letter => (12_240_u32, 15_840_u32),
            PageSize::A4 => (11_906_u32, 16_838_u32),
        };
        let margin_twips = (resume.style.margins_in * 1440.0).round() as i32;
        let usable_w = (page_w as i32 - 2 * margin_twips).max(1440) as usize;

        let (para_after, section_before) = match resume.style.density {
            Density::Compact => (40_u32, 120_u32),
            Density::Standard => (80_u32, 180_u32),
            Density::Spacious => (120_u32, 240_u32),
        };

        let font_name = resume.style.font_family.docx_name();
        let fonts = || {
            RunFonts::new()
                .ascii(font_name)
                .hi_ansi(font_name)
                .cs(font_name)
        };

        // docx-rs sizes are in half-points.
        let body_hp = (resume.style.body_pt * 2.0).round() as usize;
        let name_hp = ((resume.style.body_pt + 6.0) * 2.0).round() as usize;
        let heading_hp = ((resume.style.body_pt + 0.5) * 2.0).round() as usize;
        let small_hp = ((resume.style.body_pt - 1.0).max(8.5) * 2.0).round() as usize;

        let mut docx = Docx::new()
            .page_size(page_w, page_h)
            .page_margin(PageMargin {
                top: margin_twips,
                left: margin_twips,
                bottom: margin_twips,
                right: margin_twips,
                header: 0,
                footer: 0,
                gutter: 0,
            })
            .created_at("1970-01-01T00:00:00Z")
            .updated_at("1970-01-01T00:00:00Z");

        // Contact block strictly in body paragraphs (never <w:hdr> / <w:ftr>).
        docx = docx.add_paragraph(
            Paragraph::new()
                .line_spacing(LineSpacing::new().after(20))
                .add_run(
                    Run::new()
                        .fonts(fonts())
                        .size(name_hp)
                        .bold()
                        .add_text(&resume.full_name),
                ),
        );
        docx = docx.add_paragraph(
            Paragraph::new()
                .line_spacing(LineSpacing::new().after(20))
                .add_run(
                    Run::new()
                        .fonts(fonts())
                        .size(heading_hp)
                        .bold()
                        .add_text(&resume.headline),
                ),
        );

        let mut meta = Vec::new();
        if !resume.location.trim().is_empty() {
            meta.push(resume.location.clone());
        }
        for item in &resume.contact_items {
            if !item.trim().is_empty() {
                meta.push(item.clone());
            }
        }
        if !meta.is_empty() {
            docx = docx.add_paragraph(
                Paragraph::new()
                    .line_spacing(LineSpacing::new().after(para_after))
                    .add_run(
                        Run::new()
                            .fonts(fonts())
                            .size(small_hp)
                            .add_text(meta.join(" | ")),
                    ),
            );
        }

        for section in &resume.sections {
            if section.entries.is_empty() {
                continue;
            }
            let borders = ParagraphBorders::with_empty().set(
                ParagraphBorder::new(ParagraphBorderPosition::Bottom)
                    .val(BorderType::Single)
                    .size(4)
                    .space(2)
                    .color("222222"),
            );
            let mut heading_p = Paragraph::new()
                .line_spacing(LineSpacing::new().before(section_before).after(40))
                .add_run(
                    Run::new()
                        .fonts(fonts())
                        .size(heading_hp)
                        .bold()
                        .add_text(&section.heading),
                );
            heading_p.property = heading_p.property.set_borders(borders);
            docx = docx.add_paragraph(heading_p);

            for entry in &section.entries {
                if let Some(date) = &entry.date_range {
                    let p = Paragraph::new()
                        .add_tab(Tab::new().val(TabValueType::Right).pos(usable_w))
                        .line_spacing(LineSpacing::new().before(40).after(10))
                        .add_run(
                            Run::new()
                                .fonts(fonts())
                                .size(body_hp)
                                .bold()
                                .add_text(&entry.title),
                        )
                        .add_run(Run::new().add_tab())
                        .add_run(Run::new().fonts(fonts()).size(small_hp).add_text(date));
                    docx = docx.add_paragraph(p);
                } else {
                    let mut run = Run::new().fonts(fonts()).size(body_hp);
                    if entry.subtitle.is_some() {
                        run = run.bold();
                    }
                    docx = docx.add_paragraph(
                        Paragraph::new()
                            .line_spacing(LineSpacing::new().before(30).after(20))
                            .add_run(run.add_text(&entry.title)),
                    );
                }

                if let Some(sub) = &entry.subtitle {
                    docx = docx.add_paragraph(
                        Paragraph::new()
                            .line_spacing(LineSpacing::new().after(20))
                            .add_run(
                                Run::new()
                                    .fonts(fonts())
                                    .size(body_hp)
                                    .italic()
                                    .add_text(sub),
                            ),
                    );
                }

                for bullet in &entry.bullets {
                    docx = docx.add_paragraph(
                        Paragraph::new()
                            .indent(Some(360), None, None, None)
                            .line_spacing(LineSpacing::new().after(para_after))
                            .add_run(
                                Run::new()
                                    .fonts(fonts())
                                    .size(body_hp)
                                    .add_text(format!("- {bullet}")),
                            ),
                    );
                }
            }
        }

        let mut cursor = Cursor::new(Vec::new());
        docx.build()
            .pack(&mut cursor)
            .map_err(|e| PortError::Render(format!("docx packing failed: {e}")))?;
        Ok(cursor.into_inner())
    }
}

/// Verifies `.docx` OOXML integrity, absence of ATS-hostile XML elements, and linear text order.
pub struct DocxVerifier;

impl DocxVerifier {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl Default for DocxVerifier {
    fn default() -> Self {
        Self::new()
    }
}

impl ArtifactVerifier for DocxVerifier {
    fn format(&self) -> OutputFormat {
        OutputFormat::Docx
    }

    fn verify(
        &self,
        resume: &ResolvedResume,
        bytes: &[u8],
    ) -> Result<VerificationReport, PortError> {
        let mut archive = ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| PortError::Verification(format!("invalid OOXML zip archive: {e}")))?;

        for idx in 0..archive.len() {
            let file = archive
                .by_index(idx)
                .map_err(|e| PortError::Verification(format!("zip entry error: {e}")))?;
            let name = file.name().to_ascii_lowercase();
            if name.starts_with("word/header") || name.starts_with("word/footer") {
                return Err(PortError::Verification(format!(
                    "ATS-hostile header/footer OOXML part found: {}",
                    file.name()
                )));
            }
        }

        let mut doc_xml = String::new();
        archive
            .by_name("word/document.xml")
            .map_err(|e| PortError::Verification(format!("missing word/document.xml: {e}")))?
            .read_to_string(&mut doc_xml)
            .map_err(|e| PortError::Verification(format!("unreadable word/document.xml: {e}")))?;

        for forbidden in ["<w:tbl", "<w:txbxContent", "<w:drawing"] {
            if doc_xml.contains(forbidden) {
                return Err(PortError::Verification(format!(
                    "ATS-hostile OOXML construct found in word/document.xml: {forbidden}"
                )));
            }
        }

        let linear_text = normalize_ws(&strip_xml_tags_and_unescape(&doc_xml));
        let mut cursor = 0usize;
        for expected in resume.linear_strings() {
            let needle = normalize_ws(&expected);
            if needle.is_empty() {
                continue;
            }
            let Some(rel_pos) = linear_text[cursor..].find(&needle) else {
                return Err(PortError::Verification(format!(
                    "DOCX linear XML order gate missing or out-of-order string: {expected}"
                )));
            };
            cursor += rel_pos + needle.len();
        }

        Ok(VerificationReport {
            format: OutputFormat::Docx,
            page_count: None,
            checks_passed: vec![
                "valid_ooxml_zip".into(),
                "no_header_footer_parts".into(),
                "no_tables_textboxes_drawings".into(),
                "linear_document_xml_order".into(),
            ],
        })
    }
}

fn strip_xml_tags_and_unescape(xml: &str) -> String {
    let mut text = String::with_capacity(xml.len() / 2);
    let mut in_tag = false;
    for ch in xml.chars() {
        match ch {
            '<' => {
                in_tag = true;
                text.push(' ');
            }
            '>' => in_tag = false,
            _ if !in_tag => text.push(ch),
            _ => {}
        }
    }
    text.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

fn normalize_ws(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use glyphgen_kernel::graph::CareerGraph;
    use glyphgen_kernel::resume::{PrivacyPolicy, StyleConfig, project_resume};
    use zip::write::SimpleFileOptions;

    use super::*;

    #[test]
    fn renders_synthetic_resume_to_valid_linear_docx() {
        let graph = CareerGraph::synthetic_fixture();
        let resume = project_resume(
            &graph,
            "platform-sre",
            &StyleConfig::default(),
            PrivacyPolicy::Public,
            None,
        )
        .unwrap();

        let bytes = DocxRenderer::new().render(&resume).unwrap();
        let report = DocxVerifier::new().verify(&resume, &bytes).unwrap();
        assert!(report.checks_passed.contains(&"linear_document_xml_order".to_owned()));
    }

    #[test]
    fn verifier_rejects_injected_table_or_header() {
        let graph = CareerGraph::synthetic_fixture();
        let resume = project_resume(
            &graph,
            "platform-sre",
            &StyleConfig::default(),
            PrivacyPolicy::Public,
            None,
        )
        .unwrap();

        let mut buf = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf);
            zw.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"<w:document><w:body><w:tbl/></w:body></w:document>")
                .unwrap();
            zw.finish().unwrap();
        }
        let err = DocxVerifier::new()
            .verify(&resume, buf.get_ref())
            .unwrap_err();
        assert!(matches!(err, PortError::Verification(msg) if msg.contains("<w:tbl")));

        let mut buf2 = Cursor::new(Vec::new());
        {
            let mut zw = zip::ZipWriter::new(&mut buf2);
            zw.start_file("word/header1.xml", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"<w:hdr/>").unwrap();
            zw.start_file("word/document.xml", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(b"<w:document><w:body/></w:document>").unwrap();
            zw.finish().unwrap();
        }
        let err2 = DocxVerifier::new()
            .verify(&resume, buf2.get_ref())
            .unwrap_err();
        assert!(matches!(err2, PortError::Verification(msg) if msg.contains("word/header1.xml")));
    }
}
