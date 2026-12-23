import { getCurrentWindow } from '@tauri-apps/api/window';

import { isMacPlatform } from '@/hotkeys/format';
import { isDragGhostWindow, isTauriRuntime } from '@/lib/popoutLocation';
import {
  defaultSettings,
  resolveWindowChrome,
  type WindowChrome,
  useSettingStore,
} from '@/stores/setting';

const SETTING_STORAGE_KEY = 'setting';

export function isMacWindowChrome(): boolean {
  return isMacPlatform();
}

export function readPersistedWindowChrome(
  raw: string | null | undefined,
): WindowChrome {
  if (raw == null || raw === '') {
    return resolveWindowChrome(defaultSettings.window_chrome);
  }
  try {
    const parsed = JSON.parse(raw) as {
      state?: { window_chrome?: unknown };
      window_chrome?: unknown;
    };
    const value = parsed.state?.window_chrome ?? parsed.window_chrome;
    return resolveWindowChrome(typeof value === 'string' ? value : null);
  } catch {
    return resolveWindowChrome(defaultSettings.window_chrome);
  }
}

export function readStoredWindowChrome(): WindowChrome {
  if (typeof localStorage === 'undefined') {
    return resolveWindowChrome(defaultSettings.window_chrome);
  }
  return readPersistedWindowChrome(localStorage.getItem(SETTING_STORAGE_KEY));
}

export async function applyWindowChrome(
  mode?: WindowChrome | null,
): Promise<void> {
  if (!isTauriRuntime() || isDragGhostWindow()) {
    return;
  }

  const chrome = resolveWindowChrome(
    mode ?? useSettingStore.getState().window_chrome,
  );
  const win = getCurrentWindow();

  try {
    if (chrome === 'native') {
      await win.setDecorations(true);
      if (isMacPlatform()) {
        await win.setTitleBarStyle('visible');
      }
      return;
    }

    if (isMacPlatform()) {
      await win.setDecorations(true);
      await win.setTitleBarStyle('overlay');
      return;
    }

    await win.setDecorations(false);
  } catch (error) {
    console.warn('applyWindowChrome failed', error);
  }
}

export function applyStoredWindowChrome(): void {
  void applyWindowChrome(readStoredWindowChrome());
}

export function formatWindowTitle(tabName?: string | null): string {
  const name = tabName?.trim();
  return name ? `${name} — Duckling` : 'Duckling';
}

export function resolveTitleBarEditorTarget(
  selectedDbId: string | null | undefined,
  dbList: { id: string; displayName: string }[],
): { dbId: string; displayName: string } | null {
  if (selectedDbId) {
    const hit = dbList.find((db) => db.id === selectedDbId);
    if (hit) {
      return { dbId: hit.id, displayName: hit.displayName };
    }
    return { dbId: selectedDbId, displayName: selectedDbId };
  }
  const first = dbList[0];
  return first ? { dbId: first.id, displayName: first.displayName } : null;
}
