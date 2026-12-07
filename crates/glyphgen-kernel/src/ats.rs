#![forbid(unsafe_code)]

use crate::resume::{PrivacyPolicy, ResolvedResume};

/// Single ATS or privacy invariant failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LintViolation {
    pub code: &'static str,
    pub message: String,
}

const CANONICAL_HEADINGS: &[&str] = &[
    "SUMMARY",
    "EXPERIENCE",
    "TECHNICAL SKILLS",
    "PROJECTS",
    "EDUCATION",
    "CERTIFICATIONS",
];

const FORBIDDEN_PLACEHOLDERS: &[&str] = &["todo", "tbd", "fixme", "[verify", "lorem ipsum"];

const FORBIDDEN_SYMBOLS: &[char] = &[
    '→', '➔', '➜', '➤', '▪', '▫', '❖', '★', '☆', '●', '◦', '✔', '✗',
];

/// Validates ATS-compliance invariants on [`ResolvedResume`] without performing I/O.
pub fn lint_ats(resume: &ResolvedResume) -> Result<(), Vec<LintViolation>> {
    let mut errors = Vec::new();

    if !(0.45..=1.0).contains(&resume.style.margins_in) {
        errors.push(LintViolation {
            code: "ATS001",
            message: format!(
                "margins_in {:.2} out of ATS-safe bounds [0.45, 1.00]",
                resume.style.margins_in
            ),
        });
    }
    if !(9.0..=12.0).contains(&resume.style.body_pt) {
        errors.push(LintViolation {
            code: "ATS002",
            message: format!(
                "body_pt {:.1} out of ATS-safe bounds [9.0, 12.0]",
                resume.style.body_pt
            ),
        });
    }
    if !(1..=2).contains(&resume.style.max_pages) {
        errors.push(LintViolation {
            code: "ATS003",
            message: format!(
                "max_pages {} out of ATS-safe bounds [1, 2]",
                resume.style.max_pages
            ),
        });
    }

    if resume.style.ats_strict {
        for section in &resume.sections {
            if !CANONICAL_HEADINGS.contains(&section.heading.as_str()) {
                errors.push(LintViolation {
                    code: "ATS004",
                    message: format!("non-canonical heading under ats_strict: {}", section.heading),
                });
            }
        }
    }

    for text in resume.linear_strings() {
        let lower = text.to_ascii_lowercase();
        for placeholder in FORBIDDEN_PLACEHOLDERS {
            if lower.contains(placeholder) {
                errors.push(LintViolation {
                    code: "ATS005",
                    message: format!("unresolved placeholder '{placeholder}' in: {text}"),
                });
            }
        }
        for ch in text.chars() {
            if FORBIDDEN_SYMBOLS.contains(&ch) || is_emoji(ch) {
                errors.push(LintViolation {
                    code: "ATS006",
                    message: format!("ATS-hostile decorative symbol '{ch}' in: {text}"),
                });
            }
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// Fail-closed PII linter preventing private contact leaks into public outputs.
pub fn lint_privacy(resume: &ResolvedResume, policy: PrivacyPolicy) -> Result<(), Vec<LintViolation>> {
    if policy != PrivacyPolicy::Public {
        return Ok(());
    }

    let mut errors = Vec::new();
    for text in resume.linear_strings() {
        let lower = text.to_ascii_lowercase();
        if lower.contains("mailto:") || contains_email_like(&text) {
            errors.push(LintViolation {
                code: "PRIV001",
                message: format!("email address or mailto link forbidden under public policy: {text}"),
            });
        }
        if contains_phone_or_ssn(&text) {
            errors.push(LintViolation {
                code: "PRIV002",
                message: format!("phone or SSN-like digit sequence forbidden under public policy: {text}"),
            });
        }
    }

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

fn is_emoji(ch: char) -> bool {
    let code = ch as u32;
    (0x1F300..=0x1FAFF).contains(&code) || (0x2600..=0x27BF).contains(&code)
}

fn contains_email_like(text: &str) -> bool {
    for token in text.split_whitespace() {
        let cleaned = token.trim_matches(|c: char| matches!(c, ',' | ';' | '(' | ')' | '<' | '>'));
        if let Some((local, domain)) = cleaned.split_once('@')
            && !local.is_empty()
            && domain.contains('.')
            && !domain.starts_with('.')
            && !domain.ends_with('.')
        {
            return true;
        }
    }
    false
}

fn contains_phone_or_ssn(text: &str) -> bool {
    // Detect grouped digit patterns like 555-019-2834, (555) 019-2834, +1-555-019-2834, 123-45-6789.
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() || bytes[i] == b'+' || bytes[i] == b'(' {
            let mut digits = 0usize;
            let mut separators = 0usize;
            let mut j = i;
            while j < bytes.len() {
                let b = bytes[j];
                if b.is_ascii_digit() {
                    digits += 1;
                } else if matches!(b, b'-' | b'.' | b' ' | b'(' | b')' | b'+') {
                    separators += 1;
                } else {
                    break;
                }
                j += 1;
            }
            if (9..=15).contains(&digits) && separators >= 2 {
                return true;
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::CareerGraph;
    use crate::resume::{StyleConfig, project_resume};

    #[test]
    fn ats_linter_rejects_placeholders_symbols_and_bad_headings() {
        let graph = CareerGraph::synthetic_fixture();
        let mut resume = project_resume(
            &graph,
            "platform-sre",
            &StyleConfig::default(),
            PrivacyPolicy::Public,
            None,
        )
        .unwrap();
        assert!(lint_ats(&resume).is_ok());

        resume.sections[0].heading = "ABOUT ME".into();
        resume.sections[1].entries[0]
            .bullets
            .push("TODO verify → 99% uptime".into());
        let errs = lint_ats(&resume).unwrap_err();
        assert!(errs.iter().any(|e| e.code == "ATS004"));
        assert!(errs.iter().any(|e| e.code == "ATS005"));
        assert!(errs.iter().any(|e| e.code == "ATS006"));
    }

    #[test]
    fn public_privacy_linter_fails_closed_on_email_and_phone() {
        let graph = CareerGraph::synthetic_fixture();
        let mut resume = project_resume(
            &graph,
            "platform-sre",
            &StyleConfig::default(),
            PrivacyPolicy::Public,
            None,
        )
        .unwrap();
        assert!(lint_privacy(&resume, PrivacyPolicy::Public).is_ok());

        resume.contact_items.push("alex@example.com".into());
        resume.contact_items.push("+1-555-019-2834".into());
        let errs = lint_privacy(&resume, PrivacyPolicy::Public).unwrap_err();
        assert!(errs.iter().any(|e| e.code == "PRIV001"));
        assert!(errs.iter().any(|e| e.code == "PRIV002"));
    }
}
