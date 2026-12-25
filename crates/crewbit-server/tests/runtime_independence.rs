//! Guard for the agent-agnostic architecture: Hermes is one optional runtime integration. Only the runtime
//! descriptor list (core) and the integration catalog/probe code may name it; nothing in startup, the
//! router wiring, auth, documents/automation, storage or the scheduler may depend on it.
use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            rust_files(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn only_the_runtime_descriptor_and_integration_adapter_code_mention_hermes() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = vec![];
    for krate in ["crewbit-core", "crewbit-store", "crewbit-server"] {
        rust_files(&root.join("crates").join(krate).join("src"), &mut files);
    }
    let mut hits: Vec<String> = files
        .iter()
        .filter(|f| {
            std::fs::read_to_string(f)
                .unwrap()
                .to_ascii_lowercase()
                .contains("hermes")
        })
        .map(|f| {
            f.strip_prefix(&root)
                .unwrap()
                .components()
                .collect::<PathBuf>()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    hits.sort();
    assert_eq!(
        hits,
        [
            "crates/crewbit-core/src/agent.rs",
            "crates/crewbit-server/src/integrations/catalog.rs",
            "crates/crewbit-server/src/integrations/mod.rs",
            "crates/crewbit-server/src/integrations/probe.rs",
        ],
        "Hermes must stay an optional adapter, never part of core orchestration, scheduling or startup"
    );
}
