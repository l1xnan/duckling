/** Query flag on the shared Vite entry. Popout windows must not touch tabs.json. */
export const POPOUT_QUERY = 'popout';

/** Window label that opened this popout, so ready/ack can return there. */
export const POPOUT_FROM_QUERY = 'from';

export const POPOUT_LABEL_PREFIX = 'popout-';

export const MAIN_WINDOW_LABEL = 'main';

/** Borderless chip that follows the pointer during a cross-window tab drag. */
export const DRAG_GHOST_QUERY = 'dragGhost';

export const DRAG_GHOST_LABEL = 'drag-ghost';

const LABEL_SAFE = /[^a-zA-Z0-9\-/:_]/g;

export function isTauriRuntime(): boolean {
  return (
    typeof window !== 'undefined' &&
    ('__TAURI_INTERNALS__' in window || '__TAURI__' in window)
  );
}

export function isPopoutSearch(search: string): boolean {
  const raw = search.startsWith('?') ? search.slice(1) : search;
  return new URLSearchParams(raw).has(POPOUT_QUERY);
}

export function popoutTabIdFromSearch(search: string): string | null {
  const raw = search.startsWith('?') ? search.slice(1) : search;
  const id = new URLSearchParams(raw).get(POPOUT_QUERY);
  return id || null;
}

export function isPopoutWindow(): boolean {
  if (typeof window === 'undefined') {
    return false;
  }
  return isPopoutSearch(window.location.search);
}

export function popoutTabIdFromLocation(): string | null {
  if (typeof window === 'undefined') {
    return null;
  }
  return popoutTabIdFromSearch(window.location.search);
}

export function popoutOpenerFromSearch(search: string): string | null {
  const raw = search.startsWith('?') ? search.slice(1) : search;
  const from = new URLSearchParams(raw).get(POPOUT_FROM_QUERY);
  return from || null;
}

export function popoutOpenerLabel(): string {
  if (typeof window === 'undefined') {
    return MAIN_WINDOW_LABEL;
  }
  return popoutOpenerFromSearch(window.location.search) ?? MAIN_WINDOW_LABEL;
}

export function isDragGhostSearch(search: string): boolean {
  const raw = search.startsWith('?') ? search.slice(1) : search;
  return new URLSearchParams(raw).get(DRAG_GHOST_QUERY) === '1';
}

export function isDragGhostWindow(): boolean {
  if (typeof window === 'undefined') {
    return false;
  }
  return isDragGhostSearch(window.location.search);
}

export function dragGhostNameFromLocation(): string {
  if (typeof window === 'undefined') {
    return '';
  }
  return new URLSearchParams(window.location.search).get('name') ?? '';
}

/** Tauri labels are alphanumeric plus `-`, `/`, `:`, `_`. */
export function popoutWindowLabel(tabId: string): string {
  return `${POPOUT_LABEL_PREFIX}${tabId.replace(LABEL_SAFE, '_')}`;
}

export function popoutWindowUrl(tabId: string, fromLabel?: string): string {
  const base = `index.html?${POPOUT_QUERY}=${encodeURIComponent(tabId)}`;
  if (!fromLabel) {
    return base;
  }
  return `${base}&${POPOUT_FROM_QUERY}=${encodeURIComponent(fromLabel)}`;
}

export function dragGhostWindowUrl(name: string): string {
  return `index.html?${DRAG_GHOST_QUERY}=1&name=${encodeURIComponent(name)}`;
}
