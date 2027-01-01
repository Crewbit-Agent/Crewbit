//! Linux run boundary for a Crew Engine (Landlock, kernel 6.7 or newer).
//!
//! The Engine may read system directories, its installation and the Project, write only its private runtime root,
//! and use TCP only for the Gateway port and, for `OpenCode`, the one port of its private helper server. It needs no root, helper binary or user namespace, so it works
//! on a VPS and inside a container. Not covered by Landlock: UDP and connections to pathname Unix sockets.
use landlock::{
    ABI, Access, AccessFs, AccessNet, CompatLevel, Compatible, NetPort, Ruleset, RulesetAttr,
    RulesetCreated, RulesetCreatedAttr, RulesetError, RulesetStatus, path_beneath_rules,
};
use std::path::{Path, PathBuf};

const ABI_NEEDED: ABI = ABI::V4;
const SYSTEM: [&str; 8] = [
    "/usr", "/bin", "/sbin", "/lib", "/lib64", "/etc", "/proc", "/sys",
];

fn ruleset() -> Result<RulesetCreated, RulesetError> {
    Ruleset::default()
        .set_compatibility(CompatLevel::HardRequirement)
        .handle_access(AccessFs::from_all(ABI_NEEDED))?
        .handle_access(AccessNet::BindTcp | AccessNet::ConnectTcp)?
        .create()
}

/// Whether this kernel can enforce the whole boundary; a partial one does not count.
#[must_use]
pub fn available() -> bool {
    ruleset().is_ok()
}

/// What one run may touch.
pub struct Rules<'a> {
    pub root: &'a Path,
    pub work: &'a Path,
    pub bin: &'a Path,
    pub install: &'a [PathBuf],
    pub gateway_port: u16,
    /// Port of the run's own helper server: the only one it may listen on.
    pub helper_port: Option<u16>,
    /// A Project Discovery turn: nothing but the Engine itself (and what its installation needs) may be executed.
    pub planning: bool,
}

/// Where the dynamic loader and shared libraries live; starting any dynamically linked Engine needs them executable.
const LOADER: [&str; 3] = ["/lib", "/lib64", "/usr/lib"];

fn restrict(r: &Rules<'_>) -> std::io::Result<()> {
    let status = apply(r).map_err(std::io::Error::other)?;
    if status == RulesetStatus::FullyEnforced {
        Ok(())
    } else {
        Err(std::io::Error::other(
            "the run boundary is only partly enforced",
        ))
    }
}

fn apply(r: &Rules<'_>) -> Result<RulesetStatus, RulesetError> {
    let read = SYSTEM
        .iter()
        .map(Path::new)
        .chain([
            r.work,
            r.bin,
            Path::new("/dev/urandom"),
            Path::new("/dev/random"),
        ])
        .chain(r.install.iter().map(PathBuf::as_path));
    let write = [r.root, Path::new("/dev/null")];
    let mut readable = AccessFs::from_read(ABI_NEEDED);
    let mut writable = AccessFs::from_all(ABI_NEEDED);
    let mut programs: Vec<&Path> = Vec::new();
    if r.planning {
        // no shell or other helper: take execute away everywhere, then give it back to the Engine alone
        readable.remove(AccessFs::Execute);
        writable.remove(AccessFs::Execute);
        programs.extend(LOADER.iter().map(Path::new));
        programs.push(r.bin);
        programs.extend(r.install.iter().map(PathBuf::as_path));
    }
    let mut rules = ruleset()?
        .add_rules(path_beneath_rules(read, readable))?
        .add_rules(path_beneath_rules(
            programs,
            AccessFs::from_read(ABI_NEEDED),
        ))?
        .add_rules(path_beneath_rules(write, writable))?
        .add_rule(NetPort::new(r.gateway_port, AccessNet::ConnectTcp))?;
    if let Some(port) = r.helper_port {
        rules = rules.add_rule(NetPort::new(
            port,
            AccessNet::BindTcp | AccessNet::ConnectTcp,
        ))?;
    }
    Ok(rules.restrict_self()?.ruleset)
}

/// Start `cmd` inside the boundary. Landlock restricts the calling thread and what it spawns, so a short-lived thread
/// restricts itself and starts the Engine; the server's own threads stay as they were.
pub fn spawn(
    cmd: &mut tokio::process::Command,
    rules: &Rules<'_>,
) -> std::io::Result<tokio::process::Child> {
    let runtime = tokio::runtime::Handle::current();
    std::thread::scope(|s| {
        s.spawn(|| {
            let _guard = runtime.enter();
            restrict(rules)?;
            cmd.spawn()
        })
        .join()
        .unwrap_or_else(|_| Err(std::io::Error::other("confinement thread failed")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn output(rules: &Rules<'_>, program: &Path, args: &[&Path]) -> Option<(bool, Vec<u8>)> {
        let mut cmd = tokio::process::Command::new(program);
        cmd.args(args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null());
        let out = spawn(&mut cmd, rules).ok()?.wait_with_output().await.ok()?;
        Some((out.status.success(), out.stdout))
    }

    #[tokio::test]
    async fn a_planning_run_can_execute_only_its_own_program() {
        if !available() {
            eprintln!("SKIP: Landlock unavailable");
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let base = std::fs::canonicalize(tmp.path()).unwrap();
        let root = base.join("run");
        std::fs::create_dir_all(&root).unwrap();
        let (inside, outside) = (root.join("in.txt"), base.join("out.txt"));
        std::fs::write(&inside, "ok").unwrap();
        std::fs::write(&outside, "host-only").unwrap();
        let cat = std::fs::canonicalize("/bin/cat").unwrap();
        let sh = std::fs::canonicalize("/bin/sh").unwrap();
        let mut rules = Rules {
            root: &root,
            work: &root,
            bin: &cat,
            install: &[],
            gateway_port: 9,
            helper_port: None,
            planning: true,
        };
        assert_eq!(
            output(&rules, &cat, &[&inside]).await,
            Some((true, b"ok".to_vec()))
        );
        let (ok, read) = output(&rules, &cat, &[&outside]).await.unwrap();
        assert!(!ok && read.is_empty(), "read outside the run");
        assert_eq!(
            output(&rules, &sh, &[]).await,
            None,
            "a shell started during planning"
        );
        // a Crew run does use helper programs
        rules.planning = false;
        assert!(
            output(&rules, &sh, &[Path::new("/dev/null")])
                .await
                .is_some()
        );
    }
}
