import type { EditorNode } from './model';

export type ComponentMaster = { id: string; name: string; root: EditorNode; version: number };
export type ComponentInstance = { id: string; componentId: string; masterVersion: number; overrides: Record<string, Record<string, string>>; detached?: boolean };
export type AssetMetadata = { name: string; mime: string; size: number };
export type PrototypeVersionSnapshot = { id: string; revision: number; treeJson: string; digest: string; createdAt: number };

function clone<T>(value: T): T { return JSON.parse(JSON.stringify(value)) as T; }

export function createComponent(id: string, name: string, root: EditorNode): ComponentMaster {
  if (!id || !name.trim()) throw new Error('component identity required');
  return { id, name: name.trim(), root: clone(root), version: 1 };
}

export function instantiateComponent(master: ComponentMaster, instanceId: string): ComponentInstance {
  if (!instanceId) throw new Error('instance identity required');
  return { id: instanceId, componentId: master.id, masterVersion: master.version, overrides: {} };
}

export function applyInstanceOverride(instance: ComponentInstance, nodeId: string, style: Record<string, string>): ComponentInstance {
  if (instance.detached) return instance;
  return { ...instance, overrides: { ...instance.overrides, [nodeId]: { ...(instance.overrides[nodeId] ?? {}), ...style } } };
}

export function detachInstance(instance: ComponentInstance): ComponentInstance { return { ...clone(instance), detached: true }; }

const ALLOWED_ASSET_MIME = new Set(['image/png', 'image/jpeg', 'image/webp', 'image/svg+xml', 'font/woff2']);
export function validateAsset(asset: AssetMetadata, maxBytes = 10 * 1024 * 1024): AssetMetadata {
  if (typeof asset.name !== 'string' || typeof asset.mime !== 'string' || !Number.isFinite(asset.size) || !asset.name.trim() || asset.name.includes('/') || asset.name.includes('\\') || !ALLOWED_ASSET_MIME.has(asset.mime) || asset.size < 0 || asset.size > maxBytes) {
    throw new Error('asset rejected');
  }
  return { ...asset, name: asset.name.trim() };
}

export function compareVersions(left: PrototypeVersionSnapshot, right: PrototypeVersionSnapshot): { changed: boolean; left: string; right: string } {
  return { changed: left.digest !== right.digest, left: left.treeJson, right: right.treeJson };
}

export function restoreVersion(snapshot: PrototypeVersionSnapshot): unknown { return JSON.parse(snapshot.treeJson); }
