//! Obsidian-compatible vault: bounded scan, incremental sync into the native knowledge store, search, and
//! conflict-checked writes (T20). The vault is a directory of Markdown files the owner approved; nothing here
//! installs, launches or inspects Obsidian itself.
//!
//! Safety rules: the root is canonicalised on every call; dot-directories (`.obsidian`, `.git`, `.trash`) and
//! symlinks are never followed; at most `MAX_FILES` files of at most `MAX_FILE` bytes are read; writes need the
//! owner's `read_write` access plus the content hash the caller last saw (`expected_hash`), go through a
//! temporary file + rename, and never overwrite or delete anything the caller did not name.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Component, Path, PathBuf};

pub const MAX_FILES: usize = 5000;
pub const MAX_FILE: u64 = 1024 * 1024;
const MAX_DEPTH: usize = 16;

#[derive(Debug)]
pub struct VaultFile {
    pub rel: String,
    pub markdown: String,
    pub hash: String,
    pub title: String,
    pub tags: Vec<String>,
    pub links: usize,
    pub size: u64,
    pub mtime_ms: i64,
}

#[derive(Debug, Default)]
pub struct Scan {
    pub files: Vec<VaultFile>,
    pub skipped_large: usize,
    pub skipped_unreadable: usize,
    pub truncated: bool,
}

pub fn digest(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut s, b| {
            use std::fmt::Write;
            let _ = write!(s, "{b:02x}");
            s
        })
}

/// Canonical vault root, or a stable error code.
pub fn root(config: &Value) -> Result<PathBuf, &'static str> {
    let path = config["path"].as_str().ok_or("VAULT_NOT_CONFIGURED")?;
    let real = std::fs::canonicalize(path).map_err(|_| "VAULT_NOT_FOUND")?;
    if !real.is_dir() {
        return Err("VAULT_NOT_FOUND");
    }
    std::fs::read_dir(&real).map_err(|_| "VAULT_ACCESS_DENIED")?;
    Ok(real)
}

/// Splits optional `---` YAML front matter from the body, returning `(front_matter, body)`.
fn front_matter(text: &str) -> (&str, &str) {
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return ("", text);
    };
    for (idx, _) in rest.match_indices("\n---") {
        let after = &rest[idx + 4..];
        if after.is_empty() || after.starts_with('\n') || after.starts_with("\r\n") {
            return (&rest[..idx], after.trim_start_matches(['\r', '\n']));
        }
    }
    ("", text)
}

fn unquote(s: &str) -> &str {
    s.trim().trim_matches(|c| c == '"' || c == '\'')
}

/// Title (front matter `title`, first `# ` heading, else file stem), tags (front matter `tags`, inline list or
/// block list, plus `#tag` words are NOT scanned), and wiki-link count.
pub fn parse(rel: &str, text: &str) -> (String, Vec<String>, usize) {
    let (fm, body) = front_matter(text);
    let mut title = None;
    let mut tags: Vec<String> = Vec::new();
    let mut in_tags = false;
    for line in fm.lines() {
        if let Some(v) = line.strip_prefix("title:") {
            title = Some(unquote(v).to_owned()).filter(|t| !t.is_empty());
            in_tags = false;
        } else if let Some(v) = line.strip_prefix("tags:") {
            let v = v.trim();
            if v.is_empty() {
                in_tags = true;
            } else {
                in_tags = false;
                tags.extend(
                    v.trim_matches(|c| c == '[' || c == ']')
                        .split(',')
                        .map(|t| unquote(t).trim_start_matches('#').to_owned())
                        .filter(|t| !t.is_empty()),
                );
            }
        } else if in_tags && let Some(v) = line.trim_start().strip_prefix("- ") {
            tags.push(unquote(v).trim_start_matches('#').to_owned());
        } else if !line.starts_with(' ') && !line.starts_with('-') {
            in_tags = false;
        }
    }
    let title = title
        .or_else(|| {
            body.lines()
                .find_map(|l| l.strip_prefix("# ").map(|t| t.trim().to_owned()))
                .filter(|t| !t.is_empty())
        })
        .unwrap_or_else(|| {
            Path::new(rel)
                .file_stem()
                .map_or_else(|| rel.to_owned(), |s| s.to_string_lossy().into_owned())
        });
    tags.truncate(32);
    let links = body.matches("[[").count();
    (title.chars().take(200).collect(), tags, links)
}

/// Bounded recursive scan of Markdown files. Symlinks and dot-entries are skipped.
pub fn scan(root: &Path) -> Scan {
    let mut out = Scan::default();
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            out.skipped_unreadable += 1;
            continue;
        };
        let mut entries: Vec<_> = entries.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for e in entries {
            let name = e.file_name();
            let name_s = name.to_string_lossy();
            if name_s.starts_with('.') {
                continue;
            }
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_symlink() {
                continue;
            }
            let path = e.path();
            if kind.is_dir() {
                if depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
                continue;
            }
            if !kind.is_file() || !name_s.to_lowercase().ends_with(".md") {
                continue;
            }
            if out.files.len() >= MAX_FILES {
                out.truncated = true;
                return out;
            }
            let Ok(meta) = e.metadata() else {
                out.skipped_unreadable += 1;
                continue;
            };
            if meta.len() > MAX_FILE {
                out.skipped_large += 1;
                continue;
            }
            let Ok(markdown) = std::fs::read_to_string(&path) else {
                out.skipped_unreadable += 1; // not UTF-8 or unreadable
                continue;
            };
            let Ok(rel) = path.strip_prefix(root) else {
                continue;
            };
            let rel = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            let (title, tags, links) = parse(&rel, &markdown);
            let mtime_ms = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .and_then(|d| i64::try_from(d.as_millis()).ok())
                .unwrap_or(0);
            out.files.push(VaultFile {
                hash: digest(&markdown),
                size: meta.len(),
                rel,
                markdown,
                title,
                tags,
                links,
                mtime_ms,
            });
        }
    }
    out
}

pub fn provenance(f: &VaultFile) -> Value {
    json!({"source": "obsidian", "relative_path": f.rel, "size": f.size, "mtime_ms": f.mtime_ms,
        "tags": f.tags, "links": f.links})
}

/// A vault-relative Markdown path: no absolute prefix, no `..`, no dot components, `.md` extension.
pub fn safe_rel(rel: &str) -> Result<PathBuf, &'static str> {
    if rel.is_empty()
        || rel.len() > 240
        || !rel.to_lowercase().ends_with(".md")
        || rel.contains('\0')
    {
        return Err("INVALID_PATH");
    }
    let p = Path::new(rel);
    for c in p.components() {
        match c {
            Component::Normal(n) if !n.to_string_lossy().starts_with('.') => {}
            _ => return Err("INVALID_PATH"),
        }
    }
    Ok(p.to_path_buf())
}

/// Conflict-checked write. `expected_hash = None` means "create; the file must not exist". Returns the new hash.
pub fn write(
    root: &Path,
    rel: &str,
    markdown: &str,
    expected_hash: Option<&str>,
) -> Result<String, &'static str> {
    if markdown.len() as u64 > MAX_FILE {
        return Err("CONTENT_TOO_LARGE");
    }
    let rel_path = safe_rel(rel)?;
    let target = root.join(&rel_path);
    let parent = target.parent().ok_or("INVALID_PATH")?;
    std::fs::create_dir_all(parent).map_err(|_| "VAULT_WRITE_DENIED")?;
    // After creating missing folders, the real parent must still be inside the real root (no symlink escape).
    let real_parent = std::fs::canonicalize(parent).map_err(|_| "VAULT_WRITE_DENIED")?;
    if !real_parent.starts_with(root) {
        return Err("INVALID_PATH");
    }
    match (std::fs::symlink_metadata(&target), expected_hash) {
        (Ok(m), _) if m.file_type().is_symlink() || !m.is_file() => return Err("INVALID_PATH"),
        (Ok(m), Some(h)) => {
            if m.len() > MAX_FILE {
                return Err("CONFLICT");
            }
            let current = std::fs::read_to_string(&target).map_err(|_| "VAULT_ACCESS_DENIED")?;
            if digest(&current) != h {
                return Err("CONFLICT");
            }
        }
        (Ok(_), None) | (Err(_), Some(_)) => return Err("CONFLICT"),
        (Err(_), None) => {}
    }
    let tmp = real_parent.join(format!(".crewbit-write-{}", uuid::Uuid::new_v4().simple()));
    std::fs::write(&tmp, markdown).map_err(|_| "VAULT_WRITE_DENIED")?;
    if std::fs::rename(
        &tmp,
        real_parent.join(target.file_name().ok_or("INVALID_PATH")?),
    )
    .is_err()
    {
        let _ = std::fs::remove_file(&tmp);
        return Err("VAULT_WRITE_DENIED");
    }
    Ok(digest(markdown))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "crewbit-vault-{tag}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::canonicalize(d).unwrap()
    }

    // Real temporary directory, real files: scan, parsing, hashing, skip rules and conflict-checked writes.
    #[test]
    fn scan_parse_and_write_on_a_real_directory() {
        let root = tmpdir("a");
        std::fs::create_dir_all(root.join("notes/deep")).unwrap();
        std::fs::create_dir_all(root.join(".obsidian")).unwrap();
        std::fs::write(root.join(".obsidian/app.md"), "hidden").unwrap();
        std::fs::write(
            root.join("a.md"),
            "---\ntitle: \"Alpha\"\ntags: [x, #y]\n---\n# Other\nSee [[b]] and [[c]]\n",
        )
        .unwrap();
        std::fs::write(root.join("notes/b.md"), "# Beta heading\nbody").unwrap();
        std::fs::write(root.join("notes/deep/c.MD"), "plain").unwrap();
        std::fs::write(root.join("notes/ignore.txt"), "x").unwrap();
        std::fs::write(root.join("big.md"), vec![b'a'; 1024 * 1024 + 1]).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hosts", root.join("link.md")).unwrap();
        let s = scan(&root);
        let rels: Vec<_> = s.files.iter().map(|f| f.rel.as_str()).collect();
        assert_eq!(rels, ["a.md", "notes/b.md", "notes/deep/c.MD"]);
        assert_eq!(s.skipped_large, 1);
        let a = &s.files[0];
        assert_eq!((a.title.as_str(), a.links), ("Alpha", 2));
        assert_eq!(a.tags, ["x", "y"]);
        assert_eq!(s.files[1].title, "Beta heading");
        assert_eq!(s.files[2].title, "c");
        assert_eq!(a.hash, digest(&a.markdown));

        // Create, then update with the right hash, then conflict with a stale hash; nothing else is touched.
        let h1 = write(&root, "new/n.md", "# N", None).unwrap();
        assert_eq!(write(&root, "new/n.md", "again", None), Err("CONFLICT"));
        let h2 = write(&root, "new/n.md", "# N2", Some(&h1)).unwrap();
        assert_eq!(write(&root, "new/n.md", "x", Some(&h1)), Err("CONFLICT"));
        assert_eq!(write(&root, "missing.md", "x", Some(&h2)), Err("CONFLICT"));
        assert_eq!(
            std::fs::read_to_string(root.join("new/n.md")).unwrap(),
            "# N2"
        );
        assert_eq!(
            std::fs::read_to_string(root.join("a.md")).unwrap().len(),
            a.markdown.len()
        );
        for bad in [
            "../x.md",
            "/etc/x.md",
            "a/../../x.md",
            ".obsidian/x.md",
            "x.txt",
            "",
        ] {
            assert_eq!(write(&root, bad, "x", None), Err("INVALID_PATH"), "{bad}");
        }
        #[cfg(unix)]
        {
            let outside = tmpdir("out");
            std::os::unix::fs::symlink(&outside, root.join("esc")).unwrap();
            assert_eq!(write(&root, "esc/x.md", "x", None), Err("INVALID_PATH"));
            assert!(!outside.join("x.md").exists());
            let _ = std::fs::remove_dir_all(outside);
        }
        assert!(
            std::fs::read_dir(root.join("new"))
                .unwrap()
                .flatten()
                .all(|e| !e
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".crewbit-write-"))
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn front_matter_edge_cases() {
        let (t, tags, links) = parse("dir/My Note.md", "no heading");
        assert_eq!((t.as_str(), tags.len(), links), ("My Note", 0, 0));
        let (_, tags, _) = parse(
            "x.md",
            "---\ntags:\n  - one\n  - \"two\"\nother: 1\n---\nbody",
        );
        assert_eq!(tags, ["one", "two"]);
        let (t, _, _) = parse("x.md", "---\nnot closed\n# Heading");
        assert_eq!(t, "Heading");
        assert_eq!(root(&json!({})), Err("VAULT_NOT_CONFIGURED"));
        assert_eq!(
            root(&json!({"path": "/definitely/not/here"})),
            Err("VAULT_NOT_FOUND")
        );
    }
}
