import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';
import { ICONS } from './paths';

// An unregistered name renders an empty box (#245). `save` is the one intentional case: Save buttons are text only (#149).
const files = (dir: string): string[] =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? files(join(dir, e.name)) : [join(dir, e.name)]));

it('registers every icon name written literally in a component', () => {
  const missing = files('src')
    .filter((f) => f.endsWith('.svelte'))
    .flatMap((f) => [...readFileSync(f, 'utf8').matchAll(/<Icon\s+name="([a-z0-9-]+)"/g)].map((m) => m[1]!))
    .filter((name) => name !== 'save' && !(name in ICONS));
  expect([...new Set(missing)]).toEqual([]);
});
