import type { EditorNode } from './model';

export const DESIGN_TOKENS = {
  space: ['0', '4px', '8px', '16px', '24px', '32px'],
  color: ['#000000', '#ffffff', '#667085', '#1d4ed8'],
} as const;
const ALLOWED_PROPERTIES = new Set(['color', 'backgroundColor', 'padding', 'margin', 'fontSize', 'borderRadius', 'display']);

export type Device = 'desktop' | 'tablet' | 'mobile';
export type DeviceOverrides = Partial<Record<Device, Record<string, string>>>;

export function validateStyle(style: Record<string, string>): Record<string, string> {
  const safe: Record<string, string> = {};
  for (const [property, value] of Object.entries(style)) {
    if (typeof value !== 'string' || !ALLOWED_PROPERTIES.has(property) || value.length > 100 || /[<>;{}\r\n]/.test(value)) continue;
    const normalized = value.trim();
    if (/javascript\s*:|expression\s*\(/i.test(normalized)) continue;
    safe[property] = normalized;
  }
  return safe;
}

export function serializeStyle(style: Record<string, string>): string {
  return Object.entries(validateStyle(style)).sort(([a], [b]) => a.localeCompare(b)).map(([key, value]) => `${key}:${value}`).join(';');
}

export function parseStyle(source: string): Record<string, string> {
  const parsed: Record<string, string> = {};
  for (const declaration of source.split(';')) {
    const [property, ...rest] = declaration.split(':');
    if (!property || rest.length === 0) continue;
    const value = rest.join(':').trim();
    Object.assign(parsed, validateStyle({ [property.trim()]: value }));
  }
  return parsed;
}

export function applyDeviceOverride(node: EditorNode, device: Device, overrides: DeviceOverrides): EditorNode {
  const style = validateStyle({ ...(node.style ?? {}), ...(overrides[device] ?? {}) });
  return { ...node, style };
}

export function exportCss(root: EditorNode): string {
  const nodes: string[] = [];
  function walk(node: EditorNode): void {
    if (/^[A-Za-z_][A-Za-z0-9_-]*$/.test(node.id) && node.style && Object.keys(node.style).length > 0) {
      nodes.push(`#${node.id}{${serializeStyle(node.style)}}`);
    }
    node.children.forEach(walk);
  }
  walk(root);
  return nodes.join('');
}
