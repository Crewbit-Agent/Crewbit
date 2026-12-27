# Integration logo attribution (#149)

Marks identify third-party products in the Integrations catalog. They are trademarks of their owners, shown only to
identify the integration or API protocol; no affiliation, sponsorship or endorsement is implied (for example, an
"OpenAI-compatible" or "Anthropic-compatible" endpoint is not an official connection to those companies).
All files are stored locally and served by Crewbit itself (no CDN, no runtime external request). Retrieved 2026-12-25 from
the owner's own domains, sanitised (XML prolog, DOCTYPE, comments, metadata and `<style>` removed; no scripts, no external
references, artwork geometry unchanged). Brand terms must be confirmed by the maintainer before release: the terms pages
below were identified but their legal wording was not independently reviewed in this change.

| File | Integration | Source (first party) | Rendering |
|---|---|---|---|
| `github.svg` | GitHub App | https://github.githubassets.com/favicons/favicon.svg (GitHub Mark; terms: https://github.com/logos) | one-colour mark, black on Light / white on Dark (the variants GitHub's logo page allows) |
| `openai.svg` | OpenAI-compatible API | https://openai.com/favicon.svg, mark path only, background tile and scheme CSS removed (terms: https://openai.com/brand) | one-colour mark, black on Light / white on Dark |
| `anthropic.svg` | Anthropic-compatible API | https://www.anthropic.com/images/icons/safari-pinned-tab.svg (Anthropic's monochrome pinned-tab mark) | one-colour mark, black on Light / white on Dark |
| `discord.svg` | Discord | https://cdn.prod.website-files.com/6257adef93867e50d84d30e2/66e278299a53f5bf88615e90_Symbol.svg, linked from https://discord.com/branding (Clyde symbol) | mark painted in Discord blurple `#5865F2` |
| `telegram.svg` | Telegram | https://telegram.org/img/t_logo.svg | artwork as published (blue gradient) |
| `obsidian.svg` | Obsidian Vault | https://obsidian.md/images/obsidian-logo-gradient.svg (terms: https://obsidian.md/brand) | artwork as published |
| `mcp.svg` | MCP Server | https://modelcontextprotocol.io/favicon.svg (same file as `docs/favicon.svg` in github.com/modelcontextprotocol/modelcontextprotocol) | artwork as published |
| `hermes-dark.png`, `hermes-light.png` | Hermes Agent | github.com/NousResearch/hermes-agent, `apps/bootstrap-installer/src-tauri/icons/icon.icon/Assets/art-dark.png` and `art-light.png` (the project's own app-icon artwork; repository licence MIT, Copyright (c) 2025 Nous Research). Only downscaled 1024 -> 128 px (sips); no recolouring or redrawing | official dark/light variants swapped by theme; no official vector exists |
| `opencode.svg` | OpenCode | https://opencode.ai/favicon.svg, inner artwork | artwork as published |

## Generic icons kept (no suitable, verifiable official asset)
- **Codex**: re-checked 2026-12-27. github.com/openai/codex contains no logo asset and developers.openai.com/codex only serves a 48 px favicon that is the generic OpenAI mark on a blue disc, not a Codex product logo. Using it (or `openai.svg`) would present another product's identity.
- **Claude Code**: re-checked 2026-12-27. github.com/anthropics/claude-code has no logo asset; the only product-labelled image is the docs-site favicon, a Claude spark on an intrinsic dark rounded tile with no stated redistribution licence. It is not bundled; the generic terminal glyph stays until Anthropic publishes a redistributable Claude Code mark.
- **HTTP Agent Adapter, Custom LLM Provider, Local Markdown, In-app, Email, Webhooks**: generic by design (no product brand).
