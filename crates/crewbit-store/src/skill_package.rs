//! Agent Skills package handling (`SKILL.md` + supporting files): frontmatter parsing, validation, safe paths,
//! content digests and a dependency-free ZIP (stored) writer for export.
//!
//! Skill content is untrusted. Nothing here executes, interprets or rewrites skill instructions; imported
//! `SKILL.md` text is kept byte-for-byte.

use sha2::{Digest, Sha256};
use std::collections::HashSet;

pub const MAX_SKILL_MD: usize = 100 * 1024;
pub const MAX_FILE: usize = 256 * 1024;
pub const MAX_FILES: usize = 64;
pub const MAX_TOTAL: usize = 2 * 1024 * 1024;
pub const MAX_PATH: usize = 200;
pub const MAX_DESCRIPTION: usize = 1024;
pub const MAX_NAME: usize = 64;
pub const MAX_TITLE: usize = 100;
pub const CATEGORIES: [&str; 11] = [
    "planning",
    "design",
    "engineering",
    "data",
    "quality",
    "security",
    "operations",
    "knowledge",
    "workforce",
    "writing",
    "general",
];

/// A rejected package or field. `field` names the offending input and `code` is a stable machine code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageError {
    pub field: &'static str,
    pub code: &'static str,
}
impl PackageError {
    const fn new(field: &'static str, code: &'static str) -> Self {
        Self { field, code }
    }
}
impl std::fmt::Display for PackageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.field, self.code)
    }
}
impl std::error::Error for PackageError {}

/// One raw top-level frontmatter entry, kept verbatim (including nested lines) so unknown keys survive edits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub key: String,
    pub lines: Vec<String>,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frontmatter {
    pub name: String,
    pub description: String,
    pub entries: Vec<Entry>,
    /// Markdown body following the closing delimiter.
    pub body: String,
}

fn is_key(s: &str) -> bool {
    !s.is_empty()
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

fn unquote(value: &str) -> Result<Option<String>, ()> {
    let v = value.trim();
    if let Some(inner) = v.strip_prefix('"') {
        let inner = inner.strip_suffix('"').ok_or(())?;
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                out.push(match chars.next().ok_or(())? {
                    'n' => '\n',
                    't' => '\t',
                    '"' => '"',
                    '\\' => '\\',
                    '/' => '/',
                    _ => return Err(()),
                });
            } else if c == '"' {
                return Err(());
            } else {
                out.push(c);
            }
        }
        return Ok(Some(out));
    }
    if let Some(inner) = v.strip_prefix('\'') {
        let inner = inner.strip_suffix('\'').ok_or(())?;
        return Ok(Some(inner.replace("''", "'")));
    }
    Ok(None)
}

/// Scalar value of a top-level entry (plain, quoted, or `|` / `>` block scalar).
fn scalar(entry: &Entry) -> Result<String, ()> {
    let first = entry.lines[0]
        .split_once(':')
        .map_or("", |(_, v)| v)
        .trim()
        .to_owned();
    let rest = &entry.lines[1..];
    let indented = |l: &&String| l.trim().is_empty() || l.starts_with(' ') || l.starts_with('\t');
    if !rest.iter().all(|l| indented(&l)) {
        return Err(());
    }
    if first.starts_with(['&', '*', '!', '{', '[', '%', '@', '`']) {
        return Err(());
    }
    if first.starts_with(['|', '>']) {
        let folded = first.starts_with('>');
        let indent = rest
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        let lines: Vec<&str> = rest
            .iter()
            .map(|l| if l.len() >= indent { &l[indent..] } else { "" })
            .collect();
        let mut out = String::new();
        for (i, l) in lines.iter().enumerate() {
            if i > 0 {
                let prev_blank = lines[i - 1].trim().is_empty();
                if folded && !l.trim().is_empty() && !prev_blank {
                    out.push(' ');
                } else if !folded || l.trim().is_empty() || prev_blank {
                    out.push('\n');
                }
            }
            out.push_str(l.trim_end());
        }
        return Ok(out.trim().to_owned());
    }
    if let Some(v) = unquote(&first)? {
        return if rest.iter().all(|l| l.trim().is_empty()) {
            Ok(v)
        } else {
            Err(())
        };
    }
    let mut out = first;
    for l in rest.iter().filter(|l| !l.trim().is_empty()) {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(l.trim());
    }
    Ok(out)
}

/// Valid Agent Skills `name`: 1–64 chars of `a-z`, `0-9`, `-`; no leading, trailing or doubled hyphen.
#[must_use]
pub fn valid_slug(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--")
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Parse `SKILL.md` frontmatter (a strict, small YAML subset: top-level `key: value` entries, nested lines
/// are preserved but not interpreted).
///
/// # Errors
/// Returns a [`PackageError`] for a missing, malformed or invalid frontmatter.
pub fn parse(skill_md: &str) -> Result<Frontmatter, PackageError> {
    if skill_md.len() > MAX_SKILL_MD {
        return Err(PackageError::new("skill_md", "SKILL_MD_TOO_LARGE"));
    }
    if skill_md.contains('\0') {
        return Err(PackageError::new("skill_md", "SKILL_MD_INVALID"));
    }
    let text = skill_md.strip_prefix('\u{feff}').unwrap_or(skill_md);
    let mut lines = text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l));
    if lines.next().map(str::trim_end) != Some("---") {
        return Err(PackageError::new("skill_md", "FRONTMATTER_MISSING"));
    }
    let mut entries: Vec<Entry> = Vec::new();
    let mut closed = false;
    let mut consumed = 1;
    for l in lines.by_ref() {
        consumed += 1;
        if l.trim_end() == "---" {
            closed = true;
            break;
        }
        if l.trim().is_empty() || l.trim_start().starts_with('#') {
            if let Some(last) = entries.last_mut() {
                last.lines.push(l.to_owned());
            }
            continue;
        }
        if l.starts_with(' ') || l.starts_with('\t') {
            entries
                .last_mut()
                .ok_or(PackageError::new("skill_md", "FRONTMATTER_INVALID"))?
                .lines
                .push(l.to_owned());
            continue;
        }
        let (key, _) = l
            .split_once(':')
            .ok_or(PackageError::new("skill_md", "FRONTMATTER_INVALID"))?;
        if !is_key(key) || entries.iter().any(|e| e.key == key) {
            return Err(PackageError::new("skill_md", "FRONTMATTER_INVALID"));
        }
        entries.push(Entry {
            key: key.to_owned(),
            lines: vec![l.to_owned()],
        });
    }
    if !closed {
        return Err(PackageError::new("skill_md", "FRONTMATTER_UNCLOSED"));
    }
    let get = |k: &str, code: &'static str| -> Result<String, PackageError> {
        let e = entries.iter().find(|e| e.key == k).ok_or_else(|| {
            PackageError::new(if k == "name" { "name" } else { "description" }, code)
        })?;
        scalar(e).map_err(|()| PackageError::new("skill_md", "FRONTMATTER_INVALID"))
    };
    let name = get("name", "NAME_REQUIRED")?;
    let description = get("description", "DESCRIPTION_REQUIRED")?;
    if !valid_slug(&name) {
        return Err(PackageError::new("name", "NAME_INVALID"));
    }
    if description.trim().is_empty() {
        return Err(PackageError::new("description", "DESCRIPTION_REQUIRED"));
    }
    if description.chars().count() > MAX_DESCRIPTION
        || description
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(PackageError::new("description", "DESCRIPTION_INVALID"));
    }
    let body: String = text
        .split('\n')
        .skip(consumed)
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Frontmatter {
        name,
        description,
        entries,
        body,
    })
}

fn quote(value: &str) -> String {
    let mut out = String::from('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Build a `SKILL.md` from registry fields. Unknown top-level frontmatter keys of `existing` (license,
/// compatibility, metadata, allowed-tools, ...) are carried over verbatim.
///
/// # Errors
/// Returns a [`PackageError`] when the name, description or resulting document is invalid.
pub fn compose(
    existing: Option<&str>,
    slug: &str,
    description: &str,
    body: &str,
) -> Result<String, PackageError> {
    if !valid_slug(slug) {
        return Err(PackageError::new("name", "NAME_INVALID"));
    }
    let description = description.trim();
    if description.is_empty() {
        return Err(PackageError::new("description", "DESCRIPTION_REQUIRED"));
    }
    if description.chars().count() > MAX_DESCRIPTION
        || description
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(PackageError::new("description", "DESCRIPTION_INVALID"));
    }
    let mut out = String::from("---\n");
    out.push_str("name: ");
    out.push_str(slug);
    out.push_str("\ndescription: ");
    out.push_str(&quote(description));
    out.push('\n');
    if let Some(Ok(fm)) = existing.map(parse) {
        for e in fm
            .entries
            .iter()
            .filter(|e| e.key != "name" && e.key != "description")
        {
            for l in &e.lines {
                out.push_str(l);
                out.push('\n');
            }
        }
    }
    out.push_str("---\n\n");
    out.push_str(body.trim());
    out.push('\n');
    if body.trim().is_empty() {
        return Err(PackageError::new("body", "INSTRUCTIONS_REQUIRED"));
    }
    parse(&out)?;
    Ok(out)
}

/// Validate and normalise a package-relative path.
///
/// # Errors
/// Rejects absolute paths, `..`/`.` segments, backslashes, drive letters, control characters, `.git`
/// segments and over-long paths.
pub fn clean_path(raw: &str) -> Result<String, PackageError> {
    let bad = || PackageError::new("files", "UNSAFE_PATH");
    if raw.is_empty()
        || raw.len() > MAX_PATH
        || raw.starts_with('/')
        || raw.contains('\\')
        || raw.contains(':')
        || raw.chars().any(char::is_control)
    {
        return Err(bad());
    }
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.eq_ignore_ascii_case(".git") {
            return Err(bad());
        }
    }
    Ok(raw.to_owned())
}

const SCRIPT_EXT: [&str; 22] = [
    "sh", "bash", "zsh", "fish", "py", "js", "mjs", "cjs", "ts", "rb", "pl", "php", "ps1", "bat",
    "cmd", "exe", "dll", "so", "dylib", "jar", "wasm", "lua",
];
/// Whether a supporting file could be executed: under `scripts/`, a script/binary extension, or a shebang.
#[must_use]
pub fn is_script(path: &str, bytes: &[u8], exec_bit: bool) -> bool {
    exec_bit
        || bytes.starts_with(b"#!")
        || path.split('/').rev().skip(1).any(|s| s == "scripts")
        || path
            .rsplit_once('.')
            .is_some_and(|(_, e)| SCRIPT_EXT.contains(&e.to_ascii_lowercase().as_str()))
}

#[must_use]
pub fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackageFile {
    pub path: String,
    pub bytes: Vec<u8>,
    pub is_script: bool,
}

/// A validated skill package: the exact `SKILL.md` text plus bounded supporting files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub skill_md: String,
    pub front: Frontmatter,
    pub files: Vec<PackageFile>,
}

impl Package {
    /// Build a package from `(path, bytes, executable_bit)` triples. A single common top-level folder is
    /// removed so a whole skill directory can be supplied as-is.
    ///
    /// # Errors
    /// Returns a [`PackageError`] for unsafe paths, limits, duplicates or a missing/invalid `SKILL.md`.
    pub fn from_files(mut raw: Vec<(String, Vec<u8>, bool)>) -> Result<Self, PackageError> {
        if raw.len() > MAX_FILES + 1 {
            return Err(PackageError::new("files", "TOO_MANY_FILES"));
        }
        for (p, _, _) in &mut raw {
            *p = clean_path(p.strip_prefix("./").unwrap_or(p))?;
        }
        if !raw.iter().any(|(p, _, _)| p == "SKILL.md")
            && let Some(root) = raw
                .iter()
                .find(|(p, _, _)| p.ends_with("/SKILL.md") && p.matches('/').count() == 1)
                .and_then(|(p, _, _)| p.split('/').next().map(str::to_owned))
            && raw
                .iter()
                .all(|(p, _, _)| p.starts_with(&format!("{root}/")))
        {
            for (p, _, _) in &mut raw {
                *p = p[root.len() + 1..].to_owned();
            }
        }
        let mut seen = HashSet::new();
        let mut total = 0usize;
        let mut skill_md = None;
        let mut files = Vec::new();
        for (path, bytes, exec) in raw {
            if !seen.insert(path.to_ascii_lowercase()) {
                return Err(PackageError::new("files", "DUPLICATE_PATH"));
            }
            if bytes.len() > MAX_FILE {
                return Err(PackageError::new("files", "FILE_TOO_LARGE"));
            }
            total += bytes.len();
            if total > MAX_TOTAL {
                return Err(PackageError::new("files", "PACKAGE_TOO_LARGE"));
            }
            if path == "SKILL.md" {
                skill_md = Some(
                    String::from_utf8(bytes)
                        .map_err(|_| PackageError::new("skill_md", "SKILL_MD_INVALID"))?,
                );
            } else {
                let is_script = is_script(&path, &bytes, exec);
                files.push(PackageFile {
                    path,
                    bytes,
                    is_script,
                });
            }
        }
        let skill_md = skill_md.ok_or(PackageError::new("skill_md", "SKILL_MD_MISSING"))?;
        let front = parse(&skill_md)?;
        if files.len() > MAX_FILES {
            return Err(PackageError::new("files", "TOO_MANY_FILES"));
        }
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(Self {
            skill_md,
            front,
            files,
        })
    }

    #[must_use]
    pub fn has_scripts(&self) -> bool {
        self.files.iter().any(|f| f.is_script)
    }
    #[must_use]
    pub fn total_bytes(&self) -> usize {
        self.skill_md.len() + self.files.iter().map(|f| f.bytes.len()).sum::<usize>()
    }
    /// Content digest over `SKILL.md` and every supporting file (path-sorted).
    #[must_use]
    pub fn digest(&self) -> String {
        let mut h = Sha256::new();
        h.update(b"SKILL.md\0");
        h.update(sha256_hex(self.skill_md.as_bytes()));
        for f in &self.files {
            h.update(b"\n");
            h.update(f.path.as_bytes());
            h.update(b"\0");
            h.update(sha256_hex(&f.bytes));
        }
        format!("{:x}", h.finalize())
    }
}

/// Title-case a slug for display (`code-review` → `Code Review`).
#[must_use]
pub fn title_from_slug(slug: &str) -> String {
    slug.split('-')
        .filter(|s| !s.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next().map_or_else(String::new, |f| {
                f.to_uppercase().collect::<String>() + c.as_str()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Derive a valid slug from a display name. Returns `None` when nothing usable remains.
#[must_use]
pub fn slugify(title: &str) -> Option<String> {
    let mut out = String::new();
    for c in title.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(MAX_NAME).collect();
    let out = out.trim_end_matches('-').to_owned();
    valid_slug(&out).then_some(out)
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// A standards-compliant ZIP (stored, no compression) with a `<root>/` top-level folder.
///
/// # Errors
/// Returns `None` if a size does not fit the 32-bit ZIP fields (cannot happen within package limits).
#[must_use]
pub fn zip_stored(root: &str, entries: &[(String, Vec<u8>)]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (path, data) in entries {
        let name = format!("{root}/{path}");
        let crc = crc32(data);
        let size = u32::try_from(data.len()).ok()?;
        let nlen = u16::try_from(name.len()).ok()?;
        let offset = u32::try_from(out.len()).ok()?;
        let common = |v: &mut Vec<u8>| {
            v.extend_from_slice(&20u16.to_le_bytes());
            v.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 names
            v.extend_from_slice(&0u16.to_le_bytes()); // stored
            v.extend_from_slice(&0u16.to_le_bytes()); // time
            v.extend_from_slice(&0x0021u16.to_le_bytes()); // date 1980-01-01
            v.extend_from_slice(&crc.to_le_bytes());
            v.extend_from_slice(&size.to_le_bytes());
            v.extend_from_slice(&size.to_le_bytes());
            v.extend_from_slice(&nlen.to_le_bytes());
            v.extend_from_slice(&0u16.to_le_bytes());
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        common(&mut out);
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        common(&mut central);
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name.as_bytes());
    }
    let cd_offset = u32::try_from(out.len()).ok()?;
    let cd_size = u32::try_from(central.len()).ok()?;
    let count = u16::try_from(entries.len()).ok()?;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = "---\nname: pdf-tools\ndescription: Extract text from PDFs. Use when handling PDF files.\nlicense: MIT\nmetadata:\n  author: someone\n---\n\n# PDF\nDo it.\n";

    #[test]
    fn parses_standard_frontmatter_and_keeps_unknown_keys() {
        let f = parse(GOOD).unwrap();
        assert_eq!(f.name, "pdf-tools");
        assert!(f.description.starts_with("Extract text"));
        assert_eq!(f.entries.len(), 4);
        assert!(f.body.contains("# PDF"));
        let c = compose(Some(GOOD), "pdf-tools", "New text.", "Body").unwrap();
        assert!(c.contains("license: MIT") && c.contains("  author: someone"));
        assert_eq!(parse(&c).unwrap().description, "New text.");
    }

    #[test]
    fn block_and_quoted_scalars() {
        let md = "---\nname: a1\ndescription: >\n  first line\n  second line\n---\nbody";
        assert_eq!(parse(md).unwrap().description, "first line second line");
        let md = "---\nname: a1\ndescription: \"Says \\\"hi\\\"\"\n---\nbody";
        assert_eq!(parse(md).unwrap().description, "Says \"hi\"");
    }

    #[test]
    fn rejects_malformed_frontmatter() {
        for md in [
            "no frontmatter",
            "---\nname: x\n",
            "---\nname: Bad Name\ndescription: d\n---\n",
            "---\nname: ok\n---\n",
            "---\nname: ok\ndescription: d\nname: again\n---\n",
            "---\nname: --bad\ndescription: d\n---\n",
            "---\nname: ok\ndescription: &anchor d\n---\n",
            "---\n: nokey\n---\n",
        ] {
            assert!(parse(md).is_err(), "{md}");
        }
        assert!(
            parse(&format!(
                "---\nname: ok\ndescription: {}\n---\n",
                "x".repeat(1025)
            ))
            .is_err()
        );
    }

    #[test]
    fn paths_are_confined() {
        for p in [
            "",
            "/etc/passwd",
            "../x",
            "a/../b",
            "a//b",
            "a\\b",
            "C:/x",
            ".git/config",
            "a/./b",
            "a/\u{7}b",
        ] {
            assert!(clean_path(p).is_err(), "{p:?}");
        }
        assert_eq!(
            clean_path("references/guide.md").unwrap(),
            "references/guide.md"
        );
    }

    #[test]
    fn package_limits_and_scripts() {
        let md = GOOD.as_bytes().to_vec();
        let p = Package::from_files(vec![
            ("pdf-tools/SKILL.md".into(), md.clone(), false),
            ("pdf-tools/scripts/run.sh".into(), b"echo".to_vec(), false),
            ("pdf-tools/references/a.md".into(), b"ref".to_vec(), false),
        ])
        .unwrap();
        assert!(p.has_scripts());
        assert_eq!(p.files.len(), 2);
        assert!(
            p.files
                .iter()
                .find(|f| f.path == "references/a.md")
                .is_some_and(|f| !f.is_script)
        );
        assert_eq!(p.digest().len(), 64);
        assert!(Package::from_files(vec![("README.md".into(), b"x".to_vec(), false)]).is_err());
        assert!(
            Package::from_files(vec![
                ("SKILL.md".into(), md.clone(), false),
                ("skill.MD".into(), md.clone(), false)
            ])
            .is_err()
        );
        assert!(
            Package::from_files(vec![
                ("SKILL.md".into(), md.clone(), false),
                ("big.bin".into(), vec![0; MAX_FILE + 1], false)
            ])
            .is_err()
        );
        let many = std::iter::once(("SKILL.md".to_owned(), md.clone(), false))
            .chain((0..=MAX_FILES).map(|i| (format!("f{i}"), vec![], false)))
            .collect();
        assert!(Package::from_files(many).is_err());
        assert!(
            Package::from_files(vec![
                ("SKILL.md".into(), md, false),
                ("../evil".into(), vec![], false)
            ])
            .is_err()
        );
    }

    #[test]
    fn slugs_and_zip() {
        assert_eq!(
            slugify("Git & GitHub Workflow").as_deref(),
            Some("git-github-workflow")
        );
        assert_eq!(slugify("***"), None);
        assert_eq!(title_from_slug("code-review"), "Code Review");
        let z = zip_stored("x", &[("SKILL.md".into(), b"hello".to_vec())]).unwrap();
        assert_eq!(&z[..4], &[0x50, 0x4b, 3, 4]);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
