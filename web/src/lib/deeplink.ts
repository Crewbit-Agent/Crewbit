// One-shot "open this thing" requests between the shell and lazily loaded pages (#203). The request is stored first and a
// window event is fired second, so a page that is already mounted reacts immediately and one that mounts later finds it.
export type OpenKind = 'execution' | 'crew' | 'notifications' | 'incident' | 'task' | 'recruitment' | 'report';
let pending: { kind: OpenKind; id: string } | undefined;
export function requestOpen(kind: OpenKind, id = ''): void {
  pending = { kind, id };
  window.dispatchEvent(new CustomEvent('crewbit-open', { detail: kind }));
}
/** Returns the id once; undefined when nothing of that kind is waiting. */
export function takeOpen(kind: OpenKind): string | undefined {
  if (pending?.kind !== kind) return undefined;
  const id = pending.id;
  pending = undefined;
  return id;
}
