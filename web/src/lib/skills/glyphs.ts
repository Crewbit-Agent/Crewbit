// Skill glyphs (#184): original, lightweight 24x24 outline glyphs in an SF-Symbols-inspired language (round caps and
// joins, one stroke weight, no fills). Static path data only, no icon library and no external request.
// Geometry is normalised: each glyph is scaled and centred so its bounds fill ~20 of the 24 units (no dead space).
export const GLYPHS: Record<string, string> = {
  'project-discovery': 'M2 12a10 10 0 1 0 19.99 0a10 10 0 1 0 -19.99 0M16.12 7.88l-2.35 5.88l-5.88 2.35l2.35 -5.88z',
  'requirements-analysis': 'M8.67 5.2h13.33M8.67 11.87h13.33M8.67 18.53h13.33M2 5.2l1.6 1.6L6.4 3.87M2 11.87l1.6 1.6L6.4 10.53M2 18.53l1.6 1.6L6.4 17.2',
  'prd-generation': 'M6.12 2h8.82l4.12 4.12v14.71a1.18 1.18 0 0 1 -1.18 1.18h-11.76a1.18 1.18 0 0 1 -1.18 -1.18v-17.65a1.18 1.18 0 0 1 1.18 -1.18zM14.94 2V6.12h4.12M9.06 12h7.06M9.06 16.12h4.71',
  'roadmap-planning': 'M2 13.76h20M6.12 13.76V8.47M12 13.76V4.94M17.88 13.76v-5.88M4.35 19.06h15.29',
  'task-decomposition': 'M8.47 2.59h7.06v5.29H8.47zM12 7.88v4.12M5.53 16.12v-4.12h12.94V16.12M2 16.12h7.06v5.29h-7.06zM14.94 16.12h7.06v5.29h-7.06z',
  'system-architecture': 'M12 2l8.89 5v10L12 22l-8.89 -5v-10zM3.11 7l8.89 5l8.89 -5M12 12v10',
  'database-design': 'M3.67 5.33c0 -1.89 3.78 -3.33 8.33 -3.33s8.33 1.44 8.33 3.33s-3.78 3.33 -8.33 3.33s-8.33 -1.44 -8.33 -3.33zM3.67 5.33v13.33c0 1.89 3.78 3.33 8.33 3.33s8.33 -1.44 8.33 -3.33V5.33M3.67 12c0 1.89 3.78 3.33 8.33 3.33s8.33 -1.44 8.33 -3.33',
  'api-design': 'M7.29 3.18c-2.35 0 -2.94 1.18 -2.94 2.94v2.35c0 1.41 -0.94 2.35 -2.35 3.53c1.41 1.18 2.35 2.12 2.35 3.53v2.35c0 1.76 0.59 2.94 2.94 2.94M16.71 3.18c2.35 0 2.94 1.18 2.94 2.94v2.35c0 1.41 0.94 2.35 2.35 3.53c-1.41 1.18 -2.35 2.12 -2.35 3.53v2.35c0 1.76 -0.59 2.94 -2.94 2.94M9.65 12h4.71',
  'ui-ux-design': 'M3.25 2.62h17.5a1.25 1.25 0 0 1 1.25 1.25v16.25a1.25 1.25 0 0 1 -1.25 1.25H3.25a1.25 1.25 0 0 1 -1.25 -1.25v-16.25a1.25 1.25 0 0 1 1.25 -1.25zM2 8.25h20M8.88 8.25v13.12',
  prototyping: 'M2 2.94h16.25v8.12M2 2.94v15h8.12M6.38 7.94h7.5M12.62 11.69l9.38 3.75l-4 1.62l-1.62 4z',
  'design-architecture-qa': 'M2 2.88h14.71v5.88M2 2.88v14.12h7.06M2 7.59h14.71M12 15.82a4.12 4.12 0 1 0 8.24 0a4.12 4.12 0 1 0 -8.24 0M19.65 18.76l2.35 2.35',
  'software-development': 'M7.62 6.38L2 12l5.62 5.62M16.38 6.38L22 12l-5.62 5.62M13.88 3.88l-3.75 16.25',
  'code-review': 'M6.44 6.13l-4.94 4.94l4.94 4.94M9.53 10.46a4.94 4.94 0 1 0 9.88 0a4.94 4.94 0 1 0 -9.88 0M18.18 14.16l4.32 4.32',
  debugging: 'M7.33 9a4.67 4.67 0 0 1 9.33 0v6.67a4.67 4.67 0 0 1 -9.33 0zM12 9.67v12M7.33 13h-5.33M16.67 13h5.33M7.33 18.33l-4 2.67M16.67 18.33l4 2.67M8.67 5.67l-2.67 -3.33M15.33 5.67l2.67 -3.33',
  refactoring: 'M2 7h16.25M13.88 2.62L18.25 7l-4.38 4.38M22 17H5.75M10.12 12.62L5.75 17l4.38 4.38',
  'software-testing': 'M9.06 2h5.88M10.24 2v7.06l-5.88 10a2.12 2.12 0 0 0 1.88 2.94h11.53a2.12 2.12 0 0 0 1.88 -2.94l-5.88 -10v-7.06M7.29 15.53h9.41',
  'security-review': 'M12 2l8.24 2.94v6.47c0 4.94 -3.29 8.71 -8.24 10.59c-4.94 -1.88 -8.24 -5.65 -8.24 -10.59V4.94zM8.47 12l2.59 2.59L15.76 9.65',
  'performance-optimization': 'M2.59 18.69a10 10 0 1 1 18.82 0M12 16.34l4.47 -5.65M12 16.34h0.01',
  'git-github-workflow': 'M2.59 4.35a2.35 2.35 0 1 0 4.71 0a2.35 2.35 0 1 0 -4.71 0M2.59 19.65a2.35 2.35 0 1 0 4.71 0a2.35 2.35 0 1 0 -4.71 0M16.71 7.88a2.35 2.35 0 1 0 4.71 0a2.35 2.35 0 1 0 -4.71 0M4.94 6.71v10.59M19.06 10.24c0 4.94 -3.53 5.88 -9.41 7.06',
  'ci-cd-deployment': 'M20.89 12a8.89 8.89 0 0 1 -15.56 5.89M3.11 12a8.89 8.89 0 0 1 15.56 -5.89M19.22 2v4.44h-4.44M4.78 22v-4.44h4.44',
  'technical-documentation': 'M6.12 2h8.82l4.12 4.12v14.71a1.18 1.18 0 0 1 -1.18 1.18h-11.76a1.18 1.18 0 0 1 -1.18 -1.18v-17.65a1.18 1.18 0 0 1 1.18 -1.18zM14.94 2V6.12h4.12M9.65 11.41L7.88 13.18l1.76 1.76M15.53 11.41L17.29 13.18l-1.76 1.76',
  'knowledge-management': 'M12 4.67c-2 -2 -5.33 -2.67 -10 -2.67v17.33c4.67 0 8 0.67 10 2.67c2 -2 5.33 -2.67 10 -2.67v-17.33c-4.67 0 -8 0.67 -10 2.67zM12 4.67v17.33',
  'knowledge-quality-control': 'M2 3.18H10.82v17.65H2zM13.18 3.18h8.82v17.65H13.18zM4.94 8.47h2.94M16.12 8.47H19.06M4.94 12.59h2.94M16.12 12.59H19.06',
  'crew-recruitment': 'M2 20.86c0 -3.77 3.09 -6.29 6.86 -6.29s6.86 2.51 6.86 6.29M4.86 7.14a4 4 0 1 0 8 0a4 4 0 1 0 -8 0M18.57 7.71v6.86M15.14 11.14h6.86',
  'skill-management': 'M12 2l9.71 5.14l-9.71 5.14L2.29 7.14zM2.29 12.29L12 17.43l9.71 -5.14M2.29 16.86L12 22l9.71 -5.14',
  'skill-quality-control': 'M9.78 2l7.78 4.22l-7.78 4.22l-7.78 -4.22zM2 11.44l7.78 4.22l3.33 -1.78M13.11 17.56a4.44 4.44 0 1 0 8.89 0a4.44 4.44 0 1 0 -8.89 0M15.33 17.56l1.67 1.67l2.78 -3.33',
};
const CATEGORY_GLYPH: Record<string, string> = {
  planning: 'roadmap-planning', design: 'ui-ux-design', engineering: 'software-development', data: 'database-design',
  quality: 'software-testing', security: 'security-review', operations: 'ci-cd-deployment', knowledge: 'knowledge-management',
  workforce: 'crew-recruitment', writing: 'technical-documentation', general: 'skill-management',
};
/** Exact slug (Built-in), then the slug of a duplicated Built-in (`-copy`, `-copy-2`), then the category fallback. */
export function glyphFor(slug: string, category: string): string {
  const base = slug.replace(/-copy(-\d+)?$/, '');
  return GLYPHS[slug] ?? GLYPHS[base] ?? GLYPHS[CATEGORY_GLYPH[category] ?? 'skill-management'] ?? GLYPHS['skill-management']!;
}
