/** Last saved body for a file-backed editor, so pop-out keeps the dirty bit. */
const baselines = new Map<string, string>();

export function setEditorBaseline(id: string, baseline: string) {
  baselines.set(id, baseline);
}

export function peekEditorBaseline(id: string): string | undefined {
  return baselines.get(id);
}

export function clearEditorBaseline(id: string) {
  baselines.delete(id);
}
