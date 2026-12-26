// Skill glyphs (#184): original, lightweight 24x24 outline glyphs in an SF-Symbols-inspired language (round caps and
// joins, one stroke weight, no fills). Static path data only, no icon library and no external request.
export const GLYPHS: Record<string, string> = {
  'project-discovery': 'M3.5 12a8.5 8.5 0 1 0 17 0 8.5 8.5 0 1 0-17 0M15.5 8.5l-2 5-5 2 2-5z',
  'requirements-analysis': 'M9.5 7h10M9.5 12h10M9.5 17h10M4.5 7l1.2 1.2L7.8 6M4.5 12l1.2 1.2L7.8 11M4.5 17l1.2 1.2L7.8 16',
  'prd-generation': 'M6.5 3.5h7.5l3.5 3.5v12.5a1 1 0 0 1-1 1h-10a1 1 0 0 1-1-1v-15a1 1 0 0 1 1-1zM14 3.5V7h3.5M9 12h6M9 15.5h4',
  'roadmap-planning': 'M3.5 13h17M7 13V8.5M12 13V5.5M17 13v-5M5.5 17.5h13',
  'task-decomposition': 'M9 3.5h6v4.5H9zM12 8v3.5M6.5 15v-3.5h11V15M3.5 15h6v4.5h-6zM14.5 15h6v4.5h-6z',
  'system-architecture': 'M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9',
  'database-design': 'M4.5 6c0-1.7 3.4-3 7.5-3s7.5 1.3 7.5 3-3.4 3-7.5 3-7.5-1.3-7.5-3zM4.5 6v12c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3V6M4.5 12c0 1.7 3.4 3 7.5 3s7.5-1.3 7.5-3',
  'api-design': 'M8 4.5c-2 0-2.5 1-2.5 2.5v2c0 1.2-.8 2-2 3 1.2 1 2 1.8 2 3v2c0 1.5.5 2.5 2.5 2.5M16 4.5c2 0 2.5 1 2.5 2.5v2c0 1.2.8 2 2 3-1.2 1-2 1.8-2 3v2c0 1.5-.5 2.5-2.5 2.5M10 12h4',
  'ui-ux-design': 'M5 4.5h14a1 1 0 0 1 1 1v13a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-13a1 1 0 0 1 1-1zM4 9h16M9.5 9v10.5',
  prototyping: 'M4 4.5h13v6.5M4 4.5v12h6.5M7.5 8.5h6M12.5 11.5l7.5 3-3.2 1.3-1.3 3.2z',
  'design-architecture-qa': 'M4 4.5h12.5v5M4 4.5v12h6M4 8.5h12.5M12.5 15.5a3.5 3.5 0 1 0 7 0 3.5 3.5 0 1 0-7 0M19 18l2 2',
  'software-development': 'M8.5 7.5L4 12l4.5 4.5M15.5 7.5L20 12l-4.5 4.5M13.5 5.5l-3 13',
  'code-review': 'M7.5 7.5l-4 4 4 4M10 11a4 4 0 1 0 8 0 4 4 0 1 0-8 0M17 14l3.5 3.5',
  debugging: 'M8.5 9.5a3.5 3.5 0 0 1 7 0v5a3.5 3.5 0 0 1-7 0zM12 10v9M8.5 12.5h-4M15.5 12.5h4M8.5 16.5l-3 2M15.5 16.5l3 2M9.5 7l-2-2.5M14.5 7l2-2.5',
  refactoring: 'M4 8h13M13.5 4.5L17 8l-3.5 3.5M20 16H7M10.5 12.5L7 16l3.5 3.5',
  'software-testing': 'M9.5 3.5h5M10.5 3.5v6l-5 8.5a1.8 1.8 0 0 0 1.6 2.5h9.8a1.8 1.8 0 0 0 1.6-2.5l-5-8.5v-6M8 15h8',
  'security-review': 'M12 3.5l7 2.5v5.5c0 4.2-2.8 7.4-7 9-4.2-1.6-7-4.8-7-9V6zM9 12l2.2 2.2L15.2 10',
  'performance-optimization': 'M4 16.5a8.5 8.5 0 1 1 16 0M12 14.5l3.8-4.8M12 14.5h.01',
  'git-github-workflow': 'M4 5.5a2 2 0 1 0 4 0 2 2 0 1 0-4 0M4 18.5a2 2 0 1 0 4 0 2 2 0 1 0-4 0M16 8.5a2 2 0 1 0 4 0 2 2 0 1 0-4 0M6 7.5v9M18 10.5c0 4.2-3 5-8 6',
  'ci-cd-deployment': 'M20 12a8 8 0 0 1-14 5.3M4 12a8 8 0 0 1 14-5.3M18.5 3v4h-4M5.5 21v-4h4',
  'technical-documentation': 'M6.5 3.5h7.5l3.5 3.5v12.5a1 1 0 0 1-1 1h-10a1 1 0 0 1-1-1v-15a1 1 0 0 1 1-1zM14 3.5V7h3.5M9.5 11.5L8 13l1.5 1.5M14.5 11.5L16 13l-1.5 1.5',
  'knowledge-management': 'M12 6.5c-1.5-1.5-4-2-7.5-2v13c3.5 0 6 .5 7.5 2 1.5-1.5 4-2 7.5-2v-13c-3.5 0-6 .5-7.5 2zM12 6.5v13',
  'knowledge-quality-control': 'M3.5 4.5H11v15H3.5zM13 4.5h7.5v15H13zM6 9h2.5M15.5 9H18M6 12.5h2.5M15.5 12.5H18',
  'crew-recruitment': 'M3.5 19.5c0-3.3 2.7-5.5 6-5.5s6 2.2 6 5.5M6 7.5a3.5 3.5 0 1 0 7 0 3.5 3.5 0 1 0-7 0M18 8v6M15 11h6',
  'skill-management': 'M12 3.5l8.5 4.5-8.5 4.5L3.5 8zM3.5 12.5L12 17l8.5-4.5M3.5 16.5L12 21l8.5-4.5',
  'skill-quality-control': 'M10.5 3.5l7 3.8-7 3.8-7-3.8zM3.5 12l7 3.8 3-1.6M13.5 17.5a4 4 0 1 0 8 0 4 4 0 1 0-8 0M15.5 17.5l1.5 1.5 2.5-3',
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
