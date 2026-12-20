import { describe, expect, it } from 'vitest';
import { applyDeviceOverride, exportCss, parseStyle, serializeStyle } from './code_sync';
import type { EditorNode } from './model';

describe('property/code synchronization', () => {
  it('round-trips only allowed deterministic declarations', () => {
    const source = serializeStyle({ padding: '16px', color: '#1d4ed8', onclick: 'bad' });
    expect(source).toBe('color:#1d4ed8;padding:16px');
    expect(parseStyle(source)).toEqual({ color: '#1d4ed8', padding: '16px' });
  });
  it('rejects executable CSS values and unsafe selectors', () => {
    expect(serializeStyle({ color: 'expression(alert(1))', padding: '4px\ncolor:red' })).toBe('');
    expect(exportCss({ id: 'bad}body{color:red', type: 'box', style: { color: 'red' }, children: [] })).toBe('');
  });
  it('applies device overrides and exports stable CSS', () => {
    const node: EditorNode = { id: 'hero', type: 'box', style: { padding: '8px' }, children: [] };
    const mobile = applyDeviceOverride(node, 'mobile', { mobile: { padding: '4px' } });
    expect(mobile.style?.padding).toBe('4px');
    expect(exportCss({ id: 'root', type: 'page', children: [mobile] })).toBe('#hero{padding:4px}');
  });
});
