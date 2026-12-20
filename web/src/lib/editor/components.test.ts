import { describe, expect, it } from 'vitest';
import { applyInstanceOverride, compareVersions, createComponent, detachInstance, instantiateComponent, restoreVersion, validateAsset } from './components';
import type { EditorNode } from './model';

const root: EditorNode = { id: 'card', type: 'box', children: [] };
describe('components, assets and versions', () => {
  it('keeps master immutable while applying instance overrides and detach', () => {
    const master = createComponent('card', 'Card', root);
    const instance = applyInstanceOverride(instantiateComponent(master, 'instance-1'), 'card', { color: 'red' });
    expect(instance.overrides.card!.color).toBe('red');
    expect(master.root.style).toBeUndefined();
    expect(detachInstance(instance).detached).toBe(true);
  });
  it('rejects unsafe or oversized assets', () => {
    expect(validateAsset({ name: 'hero.png', mime: 'image/png', size: 100 }).name).toBe('hero.png');
    expect(() => validateAsset({ name: '../secret', mime: 'image/png', size: 100 })).toThrow();
    expect(() => validateAsset({ name: 'x.exe', mime: 'application/octet-stream', size: 100 })).toThrow();
  });
  it('compares immutable snapshots and restores JSON', () => {
    const a = { id: 'v1', revision: 1, treeJson: '{"type":"page"}', digest: 'a', createdAt: 1 };
    const b = { ...a, id: 'v2', revision: 2, treeJson: '{"type":"page","x":1}', digest: 'b' };
    expect(compareVersions(a, b).changed).toBe(true);
    expect(restoreVersion(a)).toEqual({ type: 'page' });
  });
});
