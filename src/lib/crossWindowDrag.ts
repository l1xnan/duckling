import { invoke } from '@tauri-apps/api/core';
import { PhysicalPosition } from '@tauri-apps/api/dpi';
import { emit, emitTo, listen, type UnlistenFn } from '@tauri-apps/api/event';
import { cursorPosition, getCurrentWindow } from '@tauri-apps/api/window';
import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { nanoid } from 'nanoid';

import {
  DRAG_GHOST_LABEL,
  dragGhostWindowUrl,
  isDragGhostWindow,
  isTauriRuntime,
  POPOUT_LABEL_PREFIX,
} from '@/lib/popoutLocation';
import { adoptTabBundle, type PopoutTabBundle } from '@/lib/popoutState';
import {
  detachTabForDrag,
  holdPopoutForDrag,
  markPopoutDiscarded,
  presentPopout,
} from '@/lib/popoutWindow';
import {
  insertIndexFromCenters,
  rectContains,
  type ScreenRect,
} from '@/lib/crossWindowHit';
import { findLeaf } from '@/stores/tabLayout';
import { useTabsStore } from '@/stores/tabs';

export const TAB_DRAG_HIT = 'tab-drag-hit';
export const TAB_DRAG_HIT_RESULT = 'tab-drag-hit-result';
export const TAB_DRAG_DOCK = 'tab-drag-dock';
export const TAB_DRAG_DOCK_ACK = 'tab-drag-dock-ack';
export const TAB_DRAG_DOCK_CANCEL = 'tab-drag-dock-cancel';

const POLL_MS = 32;
const HIT_WAIT_MS = 140;
const DOCK_ACK_MS = 2000;
const EDGE_SLOP = 6;
const VIEWPORT_SLOP = 8;

type HitQuery = {
  requestId: string;
  x: number;
  y: number;
  source: string;
};

export type DragHit = {
  requestId?: string;
  label: string;
  hit: boolean;
  paneId?: string;
  index?: number;
  area: number;
};

type DockPayload = {
  dockId: string;
  source: string;
  bundle: PopoutTabBundle;
  paneId?: string;
  index?: number;
};

type DockAck = {
  dockId: string;
  tabId: string;
};

type Arm = {
  tabId: string;
  handedOff: boolean;
  stop: () => void;
};

let arm: Arm | null = null;
let pointerReleased = false;
let dragCancel = false;
let activePointerId = 1;
let handoffListener: (() => void) | null = null;
const dockedById = new Map<string, string>();
const cancelledDocks = new Set<string>();

export function setCrossWindowHandoffListener(listener: (() => void) | null) {
  handoffListener = listener;
}

function outsideViewport(x: number, y: number): boolean {
  return (
    x < -VIEWPORT_SLOP ||
    y < -VIEWPORT_SLOP ||
    x > window.innerWidth + VIEWPORT_SLOP ||
    y > window.innerHeight + VIEWPORT_SLOP
  );
}

function disarm() {
  arm?.stop();
  arm = null;
}

export function endCrossWindowArm() {
  if (!arm?.handedOff) {
    disarm();
  }
}

function pokeDragEnd() {
  document.dispatchEvent(
    new PointerEvent('pointerup', {
      bubbles: true,
      pointerId: activePointerId,
      button: 0,
    }),
  );
}

export function armCrossWindowDrag(tabId: string) {
  if (!isTauriRuntime() || isDragGhostWindow() || !tabId) {
    return;
  }
  if (arm?.handedOff) {
    return;
  }
  disarm();
  pointerReleased = false;
  dragCancel = false;

  const onMove = (event: PointerEvent) => {
    if (!arm || arm.handedOff) {
      return;
    }
    activePointerId = event.pointerId;
    const root = document.documentElement;
    if (!root.hasPointerCapture(event.pointerId)) {
      try {
        root.setPointerCapture(event.pointerId);
      } catch {
        /* pointer may already be outside the webview */
      }
    }
    if (!outsideViewport(event.clientX, event.clientY)) {
      return;
    }
    arm.handedOff = true;
    handoffListener?.();
    void runExternalDrag(arm.tabId);
  };

  const onUp = () => {
    pointerReleased = true;
    if (!arm?.handedOff) {
      disarm();
    }
  };

  const onCancel = () => {
    if (arm?.handedOff) {
      return;
    }
    pointerReleased = true;
    disarm();
  };

  window.addEventListener('pointermove', onMove, true);
  window.addEventListener('pointerup', onUp, true);
  window.addEventListener('pointercancel', onCancel, true);

  arm = {
    tabId,
    handedOff: false,
    stop: () => {
      window.removeEventListener('pointermove', onMove, true);
      window.removeEventListener('pointerup', onUp, true);
      window.removeEventListener('pointercancel', onCancel, true);
      try {
        document.documentElement.releasePointerCapture(activePointerId);
      } catch {
        /* not captured */
      }
    },
  };
}

function sleep(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

async function readLeftButton(): Promise<boolean | null> {
  try {
    return await invoke<boolean | null>('pointer_left_down');
  } catch {
    return null;
  }
}

async function measureLocalHit(point: {
  x: number;
  y: number;
}): Promise<DragHit | null> {
  const win = getCurrentWindow();
  let rect: ScreenRect;
  let scale = 1;
  try {
    const [pos, size, factor] = await Promise.all([
      win.innerPosition(),
      win.innerSize(),
      win.scaleFactor(),
    ]);
    scale = factor || 1;
    rect = { x: pos.x, y: pos.y, width: size.width, height: size.height };
  } catch {
    return null;
  }
  if (!rectContains(rect, point.x, point.y, EDGE_SLOP)) {
    return null;
  }
  const localX = (point.x - rect.x) / scale;
  const localY = (point.y - rect.y) / scale;
  const bars = [...document.querySelectorAll<HTMLElement>('[data-tab-bar]')];
  let best: { paneId: string; index?: number; distance: number } | null = null;
  for (const bar of bars) {
    const bounds = bar.getBoundingClientRect();
    const onBar =
      localX >= bounds.left - 8 &&
      localX <= bounds.right + 8 &&
      localY >= bounds.top - 8 &&
      localY <= bounds.bottom + 8;
    if (!onBar) {
      continue;
    }
    const paneId = bar.getAttribute('data-pane-id');
    if (!paneId) {
      continue;
    }
    const leaf = findLeaf(useTabsStore.getState().layout, paneId);
    const length = leaf?.tabIds.length ?? 0;
    const centers = [...bar.querySelectorAll<HTMLElement>('[data-tab-id]')]
      .map((el) => {
        const id = el.getAttribute('data-tab-id');
        if (!id || !leaf) {
          return null;
        }
        const index = leaf.tabIds.indexOf(id);
        if (index < 0) {
          return null;
        }
        const tabBounds = el.getBoundingClientRect();
        return { index, center: tabBounds.left + tabBounds.width / 2 };
      })
      .filter((center): center is { index: number; center: number } => center != null);
    const index = insertIndexFromCenters(centers, localX, length);
    const distance = Math.abs(localY - (bounds.top + bounds.height / 2));
    if (!best || distance < best.distance) {
      best = { paneId, index, distance };
    }
  }
  const area = Math.max(1, rect.width * rect.height);
  const label = win.label;
  if (best) {
    return {
      label,
      hit: true,
      paneId: best.paneId,
      index: best.index,
      area,
    };
  }
  return {
    label,
    hit: true,
    paneId: useTabsStore.getState().focusedPaneId,
    area,
  };
}

async function queryRemoteHits(
  point: { x: number; y: number },
  source: string,
): Promise<DragHit[]> {
  const requestId = nanoid();
  const hits: DragHit[] = [];
  const unlisten = await listen<DragHit & { requestId: string }>(
    TAB_DRAG_HIT_RESULT,
    (event) => {
      if (event.payload.requestId !== requestId || !event.payload.hit) {
        return;
      }
      hits.push(event.payload);
    },
  );
  try {
    const query: HitQuery = {
      requestId,
      x: point.x,
      y: point.y,
      source,
    };
    await emit(TAB_DRAG_HIT, query);
    await sleep(HIT_WAIT_MS);
    return hits;
  } finally {
    unlisten();
  }
}

async function resolveHit(
  point: { x: number; y: number },
  source: string,
): Promise<DragHit | null> {
  const [local, remote] = await Promise.all([
    measureLocalHit(point),
    queryRemoteHits(point, source),
  ]);
  const hits = [local, ...remote].filter((hit): hit is DragHit => !!hit?.hit);
  if (hits.length === 0) {
    return null;
  }
  hits.sort((a, b) => a.area - b.area);
  return hits[0] ?? null;
}

async function armDockAck(dockId: string): Promise<{
  done: Promise<boolean>;
  stop: () => void;
}> {
  let resolve: (ok: boolean) => void = () => {};
  const done = new Promise<boolean>((resolveAck) => {
    resolve = resolveAck;
  });
  const unlisten = await listen<DockAck>(TAB_DRAG_DOCK_ACK, (event) => {
    if (event.payload.dockId !== dockId) {
      return;
    }
    resolve(true);
  });
  return {
    done,
    stop: () => {
      unlisten();
      resolve(false);
    },
  };
}

async function dockToWindow(
  hit: DragHit,
  bundle: PopoutTabBundle,
  source: string,
): Promise<boolean> {
  const dockId = nanoid();
  const ack = await armDockAck(dockId);
  const timer = setTimeout(() => ack.stop(), DOCK_ACK_MS);
  try {
    const payload: DockPayload = {
      dockId,
      source,
      bundle,
      paneId: hit.paneId,
      index: hit.index,
    };
    await emitTo(hit.label, TAB_DRAG_DOCK, payload);
    const ok = await ack.done;
    if (!ok) {
      await emitTo(hit.label, TAB_DRAG_DOCK_CANCEL, {
        dockId,
        tabId: bundle.tab.id,
      }).catch(() => undefined);
    }
    return ok;
  } catch {
    await emitTo(hit.label, TAB_DRAG_DOCK_CANCEL, {
      dockId,
      tabId: bundle.tab.id,
    }).catch(() => undefined);
    return false;
  } finally {
    clearTimeout(timer);
    ack.stop();
  }
}

async function finishDrop(
  bundle: PopoutTabBundle,
  point: { x: number; y: number },
): Promise<boolean> {
  const source = getCurrentWindow().label;
  const hit = await resolveHit(point, source);
  if (hit) {
    if (hit.label === source) {
      adoptTabBundle(bundle, { paneId: hit.paneId, index: hit.index });
      return false;
    }
    const docked = await dockToWindow(hit, bundle, source);
    if (!docked) {
      adoptTabBundle(bundle);
      return false;
    }
    const target = await WebviewWindow.getByLabel(hit.label);
    await target?.setFocus().catch(() => undefined);
    return true;
  }

  const scale = await getCurrentWindow().scaleFactor();
  const outcome = await presentPopout(bundle, {
    detach: false,
    x: point.x / scale - 24,
    y: point.y / scale - 12,
  });
  if (outcome === 'created') {
    return true;
  }
  if (outcome !== 'repositioned') {
    adoptTabBundle(bundle);
  }
  return false;
}

async function closeEmptyPopout() {
  const label = getCurrentWindow().label;
  if (!label.startsWith(POPOUT_LABEL_PREFIX)) {
    return;
  }
  if (useTabsStore.getState().ids.length > 0) {
    return;
  }
  markPopoutDiscarded();
  await getCurrentWindow().destroy();
}

let ghostStopped = false;
let ghostFailed = false;
let ghostWindow: WebviewWindow | null = null;

async function closeGhost() {
  ghostStopped = true;
  const win =
    ghostWindow ??
    (await WebviewWindow.getByLabel(DRAG_GHOST_LABEL).catch(() => null));
  ghostWindow = null;
  await win?.destroy().catch(() => undefined);
}

function waitForWindow(win: WebviewWindow): Promise<boolean> {
  return new Promise((resolve) => {
    win.once('tauri://created', () => resolve(true));
    win.once('tauri://error', () => resolve(false));
  });
}

async function ensureGhost(
  title: string,
  point: { x: number; y: number },
): Promise<void> {
  if (ghostStopped || ghostFailed) {
    return;
  }
  if (!ghostWindow) {
    const existing = await WebviewWindow.getByLabel(DRAG_GHOST_LABEL).catch(
      () => null,
    );
    if (existing) {
      ghostWindow = existing;
    } else {
      const scale = await getCurrentWindow().scaleFactor();
      const created = new WebviewWindow(DRAG_GHOST_LABEL, {
        url: dragGhostWindowUrl(title.slice(0, 80)),
        width: 220,
        height: 32,
        x: point.x / scale + 12,
        y: point.y / scale + 12,
        decorations: false,
        alwaysOnTop: true,
        skipTaskbar: true,
        focusable: false,
        focus: false,
        resizable: false,
        shadow: false,
      });
      const ok = await waitForWindow(created);
      if (!ok || ghostStopped) {
        ghostFailed = !ok;
        await created.destroy().catch(() => undefined);
        return;
      }
      ghostWindow = created;
    }
    await ghostWindow.setIgnoreCursorEvents(true).catch(() => undefined);
  }
  if (ghostStopped || !ghostWindow) {
    return;
  }
  await ghostWindow
    .setPosition(
      new PhysicalPosition(Math.round(point.x + 12), Math.round(point.y + 12)),
    )
    .catch(() => undefined);
}

async function runExternalDrag(tabId: string) {
  ghostStopped = false;
  ghostFailed = false;
  ghostWindow = null;
  let movedAway = false;
  const onKey = (event: KeyboardEvent) => {
    if (event.key !== 'Escape') {
      return;
    }
    dragCancel = true;
    pointerReleased = true;
  };
  window.addEventListener('keydown', onKey);
  holdPopoutForDrag(true);
  try {
    const bundle = await detachTabForDrag(tabId);
    if (!bundle) {
      return;
    }
    const title = bundle.tab.displayName || 'Tab';
    try {
      while (!pointerReleased && !dragCancel) {
        const point = await cursorPosition();
        await ensureGhost(title, point);
        const down = await readLeftButton();
        if (down === false) {
          break;
        }
        await sleep(POLL_MS);
      }
      const point = await cursorPosition();
      if (dragCancel) {
        adoptTabBundle(bundle);
      } else {
        movedAway = await finishDrop(bundle, point);
      }
    } catch {
      adoptTabBundle(bundle);
      movedAway = false;
    }
  } finally {
    window.removeEventListener('keydown', onKey);
    await closeGhost();
    holdPopoutForDrag(false);
    pokeDragEnd();
    disarm();
    if (movedAway) {
      await closeEmptyPopout();
    }
  }
}

export function installCrossWindowDropTarget(): Promise<UnlistenFn> {
  const stops: Promise<UnlistenFn>[] = [
    listen<HitQuery>(TAB_DRAG_HIT, (event) => {
      const { requestId, x, y, source } = event.payload;
      if (!source || source === getCurrentWindow().label) {
        return;
      }
      void measureLocalHit({ x, y }).then((hit) => {
        const result: DragHit = hit ?? {
          label: getCurrentWindow().label,
          hit: false,
          area: 0,
        };
        void emitTo(source, TAB_DRAG_HIT_RESULT, { ...result, requestId });
      });
    }),
    listen<DockPayload>(TAB_DRAG_DOCK, (event) => {
      const { dockId, source, bundle, paneId, index } = event.payload;
      if (!bundle?.tab) {
        return;
      }
      if (dockId && cancelledDocks.has(dockId)) {
        cancelledDocks.delete(dockId);
        return;
      }
      adoptTabBundle(bundle, { paneId, index });
      if (dockId) {
        dockedById.set(dockId, bundle.tab.id);
      }
      void emitTo(source, TAB_DRAG_DOCK_ACK, {
        dockId,
        tabId: bundle.tab.id,
      });
    }),
    listen<DockAck>(TAB_DRAG_DOCK_CANCEL, (event) => {
      const dockId = event.payload.dockId;
      if (dockId) {
        cancelledDocks.add(dockId);
      }
      const tabId = dockId ? dockedById.get(dockId) : undefined;
      if (!tabId || tabId !== event.payload.tabId) {
        return;
      }
      dockedById.delete(dockId);
      useTabsStore.getState().remove(tabId, true);
    }),
  ];
  return Promise.all(stops).then((unlistens) => () => {
    for (const stop of unlistens) {
      stop();
    }
  });
}
