# OpenDesign source-to-component mapping (T04 corrective)

The authoritative source is `docs/design-reference/Crewbit-Design-Source/`. Production conversion is native Svelte; prototype HTML/JS is not embedded.

| Area | Prototype source | Svelte production | API/status | Visual/functional QA |
|---|---|---|---|---|
| Shell/navigation | `index.html`, `shell.css`, `system.css`, `components.css`, `shell.js` | `web/src/App.svelte`, `web/src/style.css` | auth/project APIs; controls local | pending screenshot diff |
| Overview | `overview.js`, `overview.css` | `App.svelte` Overview route | projects API; metrics unavailable shown honestly | pending |
| Projects | `projects.js`, `work.css` | `App.svelte` Projects route | `listProjects/createProject` real | API verified; browser pending |
| PRD/Wiki | `documents.js`, `studio.css`, `knowledge.css` | route shell | existing APIs, integration pending | pending |
| Prototype | `prototype-editor.js`, `prototype-editor.css` | route shell | existing page API; editor integration pending | pending |
| Kanban/Roadmap | `kanban.js`, `roadmap.js`, `board.css`, `roadmap.css` | route shells | existing read APIs | pending |
| Source control | `source.js`, `repository.js`, `tracking.js`, `reviews.js`, `pipelines.js`, `releases.js` | route shells | capability-dependent | unavailable states only |
| Knowledge/automation/monitoring/system | corresponding prototype JS/CSS files | route shells | capability-dependent | unavailable states only |

All 27 module IDs/routes are defined by `DESIGN.md` §2 and `DESIGN_FREEZE.md` §2. A route shell is not considered module completion; each row remains incomplete until real integration and browser visual/functional evidence exists.
