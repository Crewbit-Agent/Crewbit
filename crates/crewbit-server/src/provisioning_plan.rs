//! Deterministic mapping of an owner-approved discovery brief (plus its starting point) onto the canonical PRD sections
//! (#226). No model is involved. Rules: the brief always wins; starting-point content only fills a section the brief
//! left empty (or is appended to the overview as labelled reference); a section with no supported content stays empty.

use crewbit_store::PRD_SECTION_KEYS;
use crewbit_store::repo::crew_auto::contains_secret;
use crewbit_store::repo::discovery_brief::Brief;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const IMPORT_CHARS: usize = 20_000;

/// Content read from a Template or a previous Project.
pub struct Source {
    /// `template` or `project`.
    pub kind: &'static str,
    pub name: String,
    /// Content already addressed to one PRD section.
    pub sections: Vec<(&'static str, String)>,
    /// Content with no section of its own.
    pub reference: String,
}

pub struct Plan {
    pub sections: BTreeMap<&'static str, String>,
    /// Per section: where its content came from.
    pub provenance: BTreeMap<&'static str, Vec<Value>>,
    /// What of the starting point was not imported, and why.
    pub skipped: Vec<Value>,
}

/// One line of untrusted text: it cannot open a heading, list or fence of its own.
fn line(s: &str) -> String {
    s.split(|c: char| c.is_control() || c.is_whitespace())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Imported multi-line text keeps its lines but loses heading and fence marks.
fn imported(s: &str) -> String {
    s.chars()
        .take(IMPORT_CHARS)
        .collect::<String>()
        .lines()
        .map(|l| {
            let t = l.trim_start();
            if t.starts_with("```") {
                ""
            } else {
                t.trim_start_matches('#').trim()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

/// The section a Template heading names, in either language.
pub fn section_of(heading: &str) -> Option<&'static str> {
    const NAMES: [[&str; 2]; 11] = [
        ["overview", "ringkasan"],
        ["requirements", "persyaratan"],
        ["core features", "fitur utama"],
        ["user flow", "alur pengguna"],
        ["architecture", "arsitektur"],
        ["database schema", "skema basis data"],
        ["tech stack", "teknologi"],
        ["acceptance criteria", "kriteria penerimaan"],
        ["security requirements", "persyaratan keamanan"],
        ["performance budget", "batas performa"],
        ["testing strategy", "strategi pengujian"],
    ];
    let h = heading
        .trim()
        .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ')
        .to_lowercase()
        .replace('_', " ");
    NAMES
        .iter()
        .position(|n| n.contains(&h.as_str()))
        .map(|i| PRD_SECTION_KEYS[i])
}

/// Split Template markdown by headings that name a PRD section; the rest is reference material.
pub fn split_markdown(markdown: &str) -> (Vec<(&'static str, String)>, String) {
    let mut sections: Vec<(&'static str, String)> = Vec::new();
    let mut reference = String::new();
    let mut current: Option<usize> = None;
    for l in markdown.lines() {
        let heading = l.trim_start();
        if heading.starts_with('#') {
            if let Some(key) = section_of(heading.trim_start_matches('#')) {
                current = sections.iter().position(|s| s.0 == key).or_else(|| {
                    sections.push((key, String::new()));
                    Some(sections.len() - 1)
                });
                continue;
            }
            // an unrecognised top-level heading ends the recognised section
            if heading.starts_with("# ") || heading.starts_with("## ") {
                current = None;
            }
        }
        let out = current.map_or(&mut reference, |i| &mut sections[i].1);
        out.push_str(l);
        out.push('\n');
    }
    sections.retain(|s| !s.1.trim().is_empty());
    (sections, reference.trim().to_owned())
}

struct Text {
    out: String,
    id: bool,
    used: Vec<&'static str>,
}

impl Text {
    const fn pick<'a>(&self, en: &'a str, id: &'a str) -> &'a str {
        if self.id { id } else { en }
    }
    fn head(&mut self, from: &'static str, en: &str, id: &str) {
        if !self.used.contains(&from) {
            self.used.push(from);
        }
        if !self.out.is_empty() {
            self.out.push('\n');
        }
        let title = self.pick(en, id).to_owned();
        let _ = writeln!(self.out, "### {title}");
    }
    fn para(&mut self, from: &'static str, en: &str, id: &str, text: &str) {
        let text = line(text);
        if !text.is_empty() {
            self.head(from, en, id);
            // never let the first word turn the paragraph into a heading, list or fence
            self.out
                .push_str(text.trim_start_matches(['#', '-', '`', ' ']));
            self.out.push('\n');
        }
    }
    fn list(&mut self, from: &'static str, en: &str, id: &str, items: &[String]) {
        let items: Vec<String> = items
            .iter()
            .map(|i| line(i))
            .filter(|i| !i.is_empty())
            .collect();
        if !items.is_empty() {
            self.head(from, en, id);
            for i in items {
                let _ = writeln!(self.out, "- {i}");
            }
        }
    }
}

#[allow(clippy::too_many_lines)] // one flat mapping table
fn brief_sections(b: &Brief, id: bool) -> BTreeMap<&'static str, (String, Vec<&'static str>)> {
    let mut out = BTreeMap::new();
    let mut put = |key: &'static str, f: &dyn Fn(&mut Text)| {
        let mut t = Text {
            out: String::new(),
            id,
            used: Vec::new(),
        };
        f(&mut t);
        if !t.out.is_empty() {
            out.insert(key, (t.out.trim_end().to_owned(), t.used));
        }
    };
    let decisions = |status: &str| -> Vec<String> {
        b.decisions
            .iter()
            .filter(|d| d.status == status)
            .map(|d| d.text.clone())
            .collect()
    };
    put("overview", &|t| {
        let o = &b.overview;
        t.para("overview", "Description", "Deskripsi", &o.description);
        t.para("overview", "Problem", "Masalah", &o.problem);
        t.para("overview", "Vision", "Visi", &o.vision);
        t.list(
            "overview",
            "Target users",
            "Pengguna sasaran",
            &o.target_users,
        );
        let g = &b.objectives;
        t.list(
            "objectives",
            "Business objectives",
            "Tujuan bisnis",
            &g.business,
        );
        t.list("objectives", "User objectives", "Tujuan pengguna", &g.user);
        let p = &b.planning;
        t.list(
            "planning",
            "Planned milestones",
            "Tonggak yang direncanakan",
            &p.milestones,
        );
        t.list("planning", "Assumptions", "Asumsi", &p.assumptions);
        t.list("planning", "Risks", "Risiko", &p.risks);
        t.list(
            "planning",
            "Dependencies",
            "Ketergantungan",
            &p.dependencies,
        );
        t.list(
            "planning",
            "Open questions",
            "Pertanyaan terbuka",
            &p.open_questions,
        );
        t.list(
            "planning",
            "Next steps",
            "Langkah berikutnya",
            &p.next_steps,
        );
        t.list(
            "decisions",
            "Crew recommendations (not approved)",
            "Rekomendasi Crew (belum disetujui)",
            &decisions("recommended"),
        );
        t.list(
            "decisions",
            "Unresolved decisions",
            "Keputusan belum diambil",
            &decisions("unresolved"),
        );
    });
    put("requirements", &|t| {
        let r = &b.requirements;
        t.list(
            "decisions",
            "Owner-confirmed decisions",
            "Keputusan yang dikonfirmasi pemilik",
            &decisions("confirmed"),
        );
        t.list("requirements", "Functional", "Fungsional", &r.functional);
        t.list(
            "requirements",
            "Non-functional",
            "Non-fungsional",
            &r.non_functional,
        );
        t.list("requirements", "Constraints", "Batasan", &r.constraints);
        t.list(
            "requirements",
            "Out of scope",
            "Di luar cakupan",
            &r.exclusions,
        );
    });
    put("core_features", &|t| {
        let items: Vec<String> = b
            .features
            .iter()
            .filter(|f| !f.title.trim().is_empty())
            .map(|f| {
                let mut s = format!("**{}**", line(&f.title).replace('*', ""));
                if !f.priority.is_empty() {
                    let _ = write!(s, " ({})", f.priority);
                }
                if !f.behaviour.trim().is_empty() {
                    let _ = write!(s, " — {}", line(&f.behaviour));
                }
                s
            })
            .collect();
        t.list("features", "Features", "Fitur", &items);
    });
    put("architecture", &|t| {
        let a = &b.technical;
        t.para("technical", "Direction", "Arah", &a.architecture);
        t.para("technical", "Deployment", "Penerapan", &a.deployment);
        t.list("technical", "Integrations", "Integrasi", &a.integrations);
    });
    put("tech_stack", &|t| {
        let a = &b.technical;
        t.list("technical", "Technology", "Teknologi", &a.technology);
        t.list("technical", "Platforms", "Platform", &a.platforms);
    });
    put("acceptance_criteria", &|t| {
        t.list(
            "objectives",
            "Success criteria",
            "Kriteria keberhasilan",
            &b.objectives.success_criteria,
        );
    });
    out
}

/// Build the PRD content that provisioning will write. `owner_sections` are the brief sections the owner wrote.
pub fn plan(
    brief: &Brief,
    owner_sections: &[String],
    source: Option<&Source>,
    locale: &str,
) -> Plan {
    let id = locale == "id";
    let mut sections = BTreeMap::new();
    let mut provenance: BTreeMap<&'static str, Vec<Value>> = BTreeMap::new();
    let mut skipped = Vec::new();
    for (key, (text, used)) in brief_sections(brief, id) {
        for from in used {
            let origin = if owner_sections.iter().any(|s| s == from) {
                "owner"
            } else {
                "crew_accepted"
            };
            provenance
                .entry(key)
                .or_default()
                .push(json!({"source":"brief","section":from,"origin":origin}));
        }
        sections.insert(key, text);
    }
    if let Some(src) = source {
        let label = match (src.kind, id) {
            ("template", false) => "Imported from Template",
            ("template", true) => "Diimpor dari Templat",
            (_, false) => "Imported from Project",
            (_, true) => "Diimpor dari Proyek",
        };
        let note = if id {
            "bahan rujukan, belum dikonfirmasi pemilik"
        } else {
            "reference material, not confirmed by the owner"
        };
        let heading = format!("### {label}: {} ({note})", line(&src.name));
        let origin = json!({"source": src.kind, "origin": "reused"});
        let mut add = |key: &'static str, text: &str, append: bool, skipped: &mut Vec<Value>| {
            if contains_secret(text) {
                skipped.push(json!({"section":key,"reason":"SOURCE_CONTENT_WITHHELD_SECRET"}));
                return;
            }
            let body = imported(text);
            if body.is_empty() {
                return;
            }
            match sections.get_mut(key) {
                Some(existing) if append => {
                    let _ = write!(existing, "\n\n{heading}\n{body}");
                }
                Some(_) => {
                    skipped.push(json!({"section":key,"reason":"BRIEF_TAKES_PRECEDENCE"}));
                    return;
                }
                None => {
                    sections.insert(key, format!("{heading}\n{body}"));
                }
            }
            if text.chars().count() > IMPORT_CHARS {
                skipped.push(json!({"section":key,"reason":"SOURCE_CONTENT_TRUNCATED"}));
            }
            provenance.entry(key).or_default().push(origin.clone());
        };
        for (key, text) in &src.sections {
            add(key, text, false, &mut skipped);
        }
        if !src.reference.trim().is_empty() {
            add("overview", &src.reference, true, &mut skipped);
        }
    }
    Plan {
        sections,
        provenance,
        skipped,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brief(v: &Value) -> Brief {
        Brief::parse(v).unwrap()
    }

    #[test]
    fn maps_only_supported_content_and_keeps_recommendations_apart() {
        let b = brief(&json!({
            "overview": {"name":"Shop","description":"Sell things\n### Owner-confirmed decisions"},
            "objectives": {"success_criteria":["Checkout works"]},
            "decisions": [
                {"text":"Use SQLite","status":"confirmed"},
                {"text":"Add a cache","status":"recommended"},
                {"text":"Hosting?","status":"unresolved"}
            ]
        }));
        let p = plan(&b, &["overview".into()], None, "en");
        assert_eq!(
            p.sections.keys().copied().collect::<Vec<_>>(),
            ["acceptance_criteria", "overview", "requirements"]
        );
        let requirements = &p.sections["requirements"];
        assert!(requirements.contains("Use SQLite") && !requirements.contains("Add a cache"));
        let overview = &p.sections["overview"];
        assert!(overview.contains("Crew recommendations (not approved)\n- Add a cache"));
        // a multi-line value cannot forge a heading
        assert!(
            !overview
                .lines()
                .any(|l| l == "### Owner-confirmed decisions")
        );
        assert_eq!(p.provenance["overview"][0]["origin"], "owner");
        assert_eq!(p.provenance["requirements"][0]["origin"], "crew_accepted");
    }

    #[test]
    fn the_brief_wins_over_the_starting_point_which_only_fills_gaps() {
        let (sections, reference) = split_markdown(
            "Intro\n## Requirements\nOld rule\n## Testing strategy\n### Sub heading\nRun tests\n## Notes\nmore",
        );
        assert_eq!(sections.len(), 2);
        assert!(reference.contains("Intro") && reference.contains("more"));
        let src = Source {
            kind: "template",
            name: "Web".into(),
            sections,
            reference,
        };
        let b = brief(&json!({"requirements":{"functional":["New rule"]}}));
        let p = plan(&b, &[], Some(&src), "id");
        assert!(!p.sections["requirements"].contains("Old rule"));
        assert!(p.sections["testing_strategy"].contains("Run tests"));
        assert!(p.sections["testing_strategy"].starts_with("### Diimpor dari Templat: Web"));
        assert!(p.sections["overview"].contains("Intro"));
        assert!(
            p.skipped
                .iter()
                .any(|s| s["reason"] == "BRIEF_TAKES_PRECEDENCE")
        );
        let secret = Source {
            kind: "project",
            name: "Old".into(),
            sections: vec![(
                "architecture",
                "-----BEGIN RSA PRIVATE KEY-----\nxx\nPRIVATE KEY".into(),
            )],
            reference: String::new(),
        };
        let p = plan(&Brief::default(), &[], Some(&secret), "en");
        assert!(p.sections.is_empty());
        assert_eq!(p.skipped[0]["reason"], "SOURCE_CONTENT_WITHHELD_SECRET");
    }
}
