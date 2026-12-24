// shell.js groups and contextual routes, in source order.
export const groups = [
  { "key": "workspace", "home": "overview", "icon": "layout-dashboard", "label": ["Workspace", "Ruang Kerja"], items: [
    {"route": "overview", "label": ["Overview", "Ringkasan"], "icon": "layout-dashboard"},
    {"route": "projects", "label": ["Projects", "Proyek"], "icon": "folder-closed"},
  ] },
  { "key": "development", "home": "kanban", "icon": "kanban", "label": ["Development", "Pengembangan"], items: [
    {"route": "prd", "label": ["PRD Studio", "Studio PRD"], "icon": "file-text"},
    {"route": "prototype", "label": ["Prototype Studio", "Studio Prototipe"], "icon": "monitor"},
    {"route": "kanban", "label": ["Kanban", "Kanban"], "icon": "kanban"},
    {"route": "roadmap", "label": ["Roadmap", "Peta Jalan"], "icon": "route"},
    {"route": "wiki", "label": ["Wiki Codebase", "Wiki Codebase"], "icon": "book-open"},
  ] },
  { "key": "source", "home": "repository", "icon": "git-branch", "label": ["Source Control", "Kontrol Versi"], items: [
    {"route": "repository", "label": ["Repository", "Repositori"], "icon": "folder-git-2"},
    {"route": "issues", "label": ["Issues", "Issue"], "icon": "circle-dot"},
    {"route": "branches", "label": ["Branches", "Branch"], "icon": "git-branch"},
    {"route": "pull-requests", "label": ["Pull Requests", "Pull Request"], "icon": "git-pull-request"},
    {"route": "ci", "label": ["CI/CD", "CI/CD"], "icon": "workflow"},
    {"route": "releases", "label": ["Releases", "Rilis"], "icon": "tag"},
  ] },
  { "key": "knowledge", "home": "templates", "icon": "book-open", "label": ["Knowledge", "Pengetahuan"], items: [
    {"route": "templates", "label": ["Template Library", "Pustaka Template"], "icon": "layout-grid"},
    {"route": "knowledge", "label": ["Knowledge Base", "Basis Pengetahuan"], "icon": "book-open"},
    {"route": "history", "label": ["Project History", "Riwayat Proyek"], "icon": "history"},
  ] },
  { "key": "automation", "home": "agents", "icon": "workflow", "label": ["Automation", "Otomasi"], items: [
    {"route": "agents", "label": ["Agents", "Agent"], "icon": "bot"},
    {"route": "skills", "label": ["Skills", "Skill"], "icon": "sparkles"},
    {"route": "workflows", "label": ["Workflows", "Alur Kerja"], "icon": "workflow"},
  ] },
  { "key": "monitoring", "home": "health", "icon": "activity", "label": ["Monitoring", "Pemantauan"], items: [
    {"route": "health", "label": ["Agent Health", "Kesehatan Agent"], "icon": "heart-pulse"},
    {"route": "recovery", "label": ["Recovery Center", "Pusat Pemulihan"], "icon": "shield-alert"},
    {"route": "logs", "label": ["Execution Logs", "Log Eksekusi"], "icon": "logs"},
    {"route": "usage", "label": ["Token & Cost", "Token & Biaya"], "icon": "wallet"},
    {"route": "resources", "label": ["Resource Monitor", "Monitor Resource"], "icon": "cpu"},
  ] },
  { "key": "system", "home": "integrations", "icon": "settings", "label": ["System", "Sistem"], items: [
    {"route": "integrations", "label": ["Integrations", "Integrasi"], "icon": "plug"},
    {"route": "notifications", "label": ["Notifications", "Notifikasi"], "icon": "bell"},
    {"route": "settings", "label": ["Settings", "Pengaturan"], "icon": "settings"},
  ] },
] as const;

// Owner-approved fixed primary bar (2026-12-24, #140): only these groups are ever rendered in the
// primary navbar; every other registered group is reachable exclusively through More.
const primaryKeys: readonly string[] = ['workspace', 'development', 'source', 'knowledge'];
export const primaryGroups = groups.filter(g => primaryKeys.includes(g.key));
export const overflowGroups = groups.filter(g => !primaryKeys.includes(g.key));

// Compact-layout floating bottom bar (#140): same five entries as the top bar, with the icons and
// short labels that fit narrow screens. Keys must match primaryGroups plus "more"; the full group
// label stays the accessible name. Visible text must be whole words of that name (WCAG 2.5.3), so
// only multi-word labels are shortened (Source Control -> Source, Ruang Kerja -> Ruang).
export const bottomNav = [
  { key: 'workspace', icon: 'layout-grid', short: ['Workspace', 'Ruang'] },
  { key: 'development', icon: 'code-xml', short: ['Development', 'Pengembangan'] },
  { key: 'source', icon: 'git-branch', short: ['Source', 'Versi'] },
  { key: 'knowledge', icon: 'book-open', short: ['Knowledge', 'Pengetahuan'] },
  { key: 'more', icon: 'ellipsis', short: ['More', 'Lainnya'] },
] as const;
