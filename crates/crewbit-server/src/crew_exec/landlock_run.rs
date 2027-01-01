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
}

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
    let mut rules = ruleset()?
        .add_rules(path_beneath_rules(read, AccessFs::from_read(ABI_NEEDED)))?
        .add_rules(path_beneath_rules(write, AccessFs::from_all(ABI_NEEDED)))?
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
