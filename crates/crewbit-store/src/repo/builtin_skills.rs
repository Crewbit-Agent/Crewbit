//! Built-in Skill catalog: 26 technology-agnostic skills embedded in the binary (no download, no network).
//! Each entry is a standard Agent Skills package under `builtin-skills/<slug>/`.

use super::BuiltinDef;

macro_rules! skill {
    ($slug:literal, $title:literal, $cat:literal, [$($f:literal),*]) => {
        skill!($slug, $title, $cat, 1, [$($f),*])
    };
    ($slug:literal, $title:literal, $cat:literal, $ver:literal, [$($f:literal),*]) => {
        BuiltinDef {
            slug: $slug,
            title: $title,
            category: $cat,
            version: $ver,
            skill_md: include_str!(concat!("../../builtin-skills/", $slug, "/SKILL.md")),
            files: &[$(($f, include_str!(concat!("../../builtin-skills/", $slug, "/", $f)))),*],
        }
    };
}

pub const BUILTINS: [BuiltinDef; 26] = [
    skill!("project-discovery", "Project Discovery", "planning", []),
    skill!(
        "requirements-analysis",
        "Requirements Analysis",
        "planning",
        []
    ),
    skill!(
        "prd-generation",
        "PRD Generation",
        "planning",
        ["references/prd-template.md"]
    ),
    skill!("roadmap-planning", "Roadmap Planning", "planning", []),
    skill!("task-decomposition", "Task Decomposition", "planning", []),
    skill!(
        "system-architecture",
        "System Architecture",
        "design",
        ["references/adr-template.md"]
    ),
    skill!("database-design", "Database Design", "design", []),
    skill!("api-design", "API Design", "design", []),
    skill!("ui-ux-design", "UI/UX Design", "design", []),
    skill!("prototyping", "Prototyping", "design", []),
    skill!(
        "design-architecture-qa",
        "Design & Architecture QA",
        "design",
        2,
        []
    ),
    skill!(
        "software-development",
        "Software Development",
        "engineering",
        []
    ),
    skill!("code-review", "Code Review", "engineering", []),
    skill!("debugging", "Debugging", "engineering", []),
    skill!("refactoring", "Refactoring", "engineering", []),
    skill!("software-testing", "Software Testing", "quality", []),
    skill!(
        "security-review",
        "Security Review",
        "security",
        ["references/checklist.md"]
    ),
    skill!(
        "performance-optimization",
        "Performance Optimization",
        "quality",
        []
    ),
    skill!(
        "git-github-workflow",
        "Git & GitHub Workflow",
        "operations",
        []
    ),
    skill!("ci-cd-deployment", "CI/CD & Deployment", "operations", []),
    skill!(
        "technical-documentation",
        "Technical Documentation",
        "knowledge",
        []
    ),
    skill!(
        "knowledge-management",
        "Knowledge Management",
        "knowledge",
        []
    ),
    skill!(
        "knowledge-quality-control",
        "Knowledge Quality Control",
        "knowledge",
        []
    ),
    // v2: recruitment is a proposal that requires explicit owner approval. v3: reporting line and report rules.
    skill!("crew-recruitment", "Crew Recruitment", "workforce", 3, []),
    skill!("skill-management", "Skill Management", "workforce", []),
    skill!(
        "skill-quality-control",
        "Skill Quality Control",
        "workforce",
        []
    ),
];
