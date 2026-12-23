import { LogicalPosition } from '@tauri-apps/api/dpi';
import { emitTo, listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { WebviewWindow } from '@tauri-apps/api/webviewWindow';
import { nanoid } from 'nanoid';

import { flushEditorViewState } from '@/components/editor/attachEditorViewState';
import { flushWriteScratch, isScratchPath } from '@/lib/scratchSql';
import {
  isPopoutWindow,
  isTauriRuntime,
  MAIN_WINDOW_LABEL,
  popoutTabIdFromLocation,
  popoutWindowLabel,
  popoutWindowUrl,
} from '@/lib/popoutLocation';
import { isMacWindowChrome } from '@/lib/windowChrome';
import {
  resolveWindowChrome,
  useSettingStore,
} from '@/stores/setting';
import {
  adoptTabBundle,
  capturePopoutBundles,
  captureTabBundle,
  type PopoutTabBundle,
} from '@/lib/popoutState';
import { useTabsStore, type EditorContextType, type TabContextType } from '@/stores/tabs';

export const POPOUT_READY = 'tab-popout-ready';
export const POPOUT_DELIVER = 'tab-popout-deliver';
export const POPOUT_ACK = 'tab-popout-ack';
export const POPOUT_RETURN = 'tab-popout-return';

const READY_MS = 8000;

type ReadyPayload = { tabId: string };
type ReturnPayload = { bundles: PopoutTabBundle[] };

let popoutDiscarded = false;
let popoutReturning = false;
let popoutDragHeld = false;
let deliverReady: Promise<void> | null = null;
let adoptHandler: ((bundle: PopoutTabBundle) => void) | null = null;

export function holdPopoutForDrag(held: boolean) {
  popoutDragHeld = held;
}

export function isPopoutDragHeld(): boolean {
  return popoutDragHeld;
}

export function isPopoutDiscarded(): boolean {
  return popoutDiscarded;
}

export function markPopoutDiscarded() {
  popoutDiscarded = true;
}

export function setPopoutAdoptHandler(
  handler: ((bundle: PopoutTabBundle) => void) | null,
) {
  adoptHandler = handler;
}

async function flushEditorTab(tab: TabContextType) {
  if (tab.type !== 'editor') {
    return;
  }
  flushEditorViewState(tab.id);
  const path = (tab as EditorContextType).path;
  if (isScratchPath(path)) {
    await flushWriteScratch(tab.id);
  }
}

function ensureDeliverListener(): Promise<void> {
  if (!isTauriRuntime()) {
    return Promise.resolve();
  }
  if (!deliverReady) {
    deliverReady = listen<PopoutTabBundle>(POPOUT_DELIVER, (event) => {
      adoptHandler?.(event.payload);
    }).then(() => undefined);
  }
  return deliverReady;
}

export async function detachTabForDrag(
  tabId: string,
): Promise<PopoutTabBundle | null> {
  const tab = useTabsStore.getState().tabs[tabId];
  if (!tab) {
    return null;
  }
  await flushEditorTab(tab);
  const latest = useTabsStore.getState().tabs[tabId] ?? tab;
  const bundle = captureTabBundle(latest);
  useTabsStore.getState().remove(tabId, true);
  return bundle;
}

export type PresentPopoutResult = 'created' | 'focused' | 'repositioned';

export type PresentPopoutOptions = {
  /** Remove the tab from this window after the new one acknowledges. Default true. */
  detach?: boolean;
  /** Logical top-left of the new window. */
  x?: number;
  y?: number;
};

export async function presentPopout(
  bundle: PopoutTabBundle,
  options?: PresentPopoutOptions,
): Promise<PresentPopoutResult> {
  const detach = options?.detach !== false;
  const tab = bundle.tab;
  let label = popoutWindowLabel(tab.id);
  const here = getCurrentWindow().label;
  const existing = await WebviewWindow.getByLabel(label);

  if (
    existing &&
    !detach &&
    existing.label === here &&
    useTabsStore.getState().ids.length === 0
  ) {
    adoptTabBundle(bundle);
    if (options?.x != null && options.y != null) {
      await existing.setPosition(new LogicalPosition(options.x, options.y));
    }
    return 'repositioned';
  }

  if (existing && detach) {
    await existing.setFocus();
    return 'focused';
  }

  if (existing) {
    label = popoutWindowLabel(`${tab.id}-${nanoid(4)}`);
  }

  const positioned = options?.x != null && options.y != null;

  let resolveReady: () => void = () => {};
  let rejectReady: (error: Error) => void = () => {};
  const ready = new Promise<void>((resolve, reject) => {
    resolveReady = resolve;
    rejectReady = reject;
  });
  let resolveAck: () => void = () => {};
  let rejectAck: (error: Error) => void = () => {};
  const acked = new Promise<void>((resolve, reject) => {
    resolveAck = resolve;
    rejectAck = reject;
  });

  let readySeen = false;
  let ackSeen = false;
  const unlistenReady = await listen<ReadyPayload>(POPOUT_READY, (event) => {
    if (event.payload.tabId !== tab.id || readySeen) {
      return;
    }
    readySeen = true;
    resolveReady();
  });
  const unlistenAck = await listen<ReadyPayload>(POPOUT_ACK, (event) => {
    if (event.payload.tabId !== tab.id || ackSeen) {
      return;
    }
    ackSeen = true;
    resolveAck();
  });

  const readyTimer = setTimeout(() => {
    rejectReady(new Error('popout ready timed out'));
  }, READY_MS);
  const ackTimer = setTimeout(() => {
    rejectAck(new Error('popout ack timed out'));
  }, READY_MS * 2);

  const chrome = resolveWindowChrome(
    useSettingStore.getState().window_chrome,
  );
  const mac = isMacWindowChrome();
  const win = new WebviewWindow(label, {
    url: popoutWindowUrl(tab.id, here),
    title: tab.displayName || 'Duckling',
    width: 1000,
    height: 720,
    center: !positioned,
    x: positioned ? options?.x : undefined,
    y: positioned ? options?.y : undefined,
    focus: true,
    resizable: true,
    decorations: chrome === 'native' || mac,
    titleBarStyle: chrome === 'custom' && mac ? 'overlay' : undefined,
  });
  win.once('tauri://error', () => {
    rejectReady(new Error('popout window failed'));
  });

  try {
    await ready;
    clearTimeout(readyTimer);
    await emitTo(label, POPOUT_DELIVER, bundle);
    await acked;
    clearTimeout(ackTimer);
    if (detach) {
      useTabsStore.getState().remove(tab.id, true);
    }
    return 'created';
  } catch (error) {
    clearTimeout(readyTimer);
    clearTimeout(ackTimer);
    const opened = await WebviewWindow.getByLabel(label).catch(() => null);
    await opened?.destroy().catch(() => undefined);
    throw error;
  } finally {
    unlistenReady();
    unlistenAck();
  }
}

export async function openTabInNewWindow(tab: TabContextType): Promise<void> {
  if (!isTauriRuntime() || isPopoutWindow()) {
    throw new Error('popout unavailable');
  }
  const label = popoutWindowLabel(tab.id);
  const existing = await WebviewWindow.getByLabel(label);
  if (existing) {
    await existing.setFocus();
    return;
  }

  await flushEditorTab(useTabsStore.getState().tabs[tab.id] ?? tab);
  const bundle = captureTabBundle(useTabsStore.getState().tabs[tab.id] ?? tab);
  await presentPopout(bundle, { detach: true });
}

export async function returnPopoutToMain(): Promise<void> {
  if (!isPopoutWindow() || popoutReturning || popoutDiscarded) {
    return;
  }
  popoutReturning = true;
  try {
    const state = useTabsStore.getState();
    for (const id of state.ids) {
      const tab = state.tabs[id];
      if (tab) {
        await flushEditorTab(tab);
      }
    }
    const bundles = capturePopoutBundles();
    const main = await WebviewWindow.getByLabel(MAIN_WINDOW_LABEL);
    if (main && bundles.length > 0) {
      const payload: ReturnPayload = { bundles };
      await emitTo(MAIN_WINDOW_LABEL, POPOUT_RETURN, payload);
    }
  } catch (error) {
    popoutReturning = false;
    throw error;
  }
  await getCurrentWindow().destroy();
}

export function installPopoutReturnListener(): Promise<UnlistenFn> {
  return listen<ReturnPayload>(POPOUT_RETURN, (event) => {
    for (const bundle of event.payload.bundles ?? []) {
      adoptTabBundle(bundle);
    }
  });
}

export function installPopoutCloseListener(): Promise<UnlistenFn> {
  return getCurrentWindow().onCloseRequested((event) => {
    if (popoutDragHeld) {
      event.preventDefault();
      return;
    }
    if (
      popoutDiscarded ||
      popoutReturning ||
      useTabsStore.getState().ids.length === 0
    ) {
      return;
    }
    event.preventDefault();
    void returnPopoutToMain();
  });
}

export function startPopoutDeliverListener(): Promise<void> {
  return ensureDeliverListener();
}

export function currentPopoutTabId(): string | null {
  return popoutTabIdFromLocation();
}
