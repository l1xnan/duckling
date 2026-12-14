import { emitTo } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useEffect, useState } from 'react';

import { installCrossWindowDropTarget } from '@/lib/crossWindowDrag';
import {
  isDragGhostWindow,
  isPopoutWindow,
  isTauriRuntime,
  popoutOpenerLabel,
} from '@/lib/popoutLocation';
import { adoptTabBundle } from '@/lib/popoutState';
import {
  currentPopoutTabId,
  installPopoutCloseListener,
  installPopoutReturnListener,
  isPopoutDragHeld,
  markPopoutDiscarded,
  POPOUT_ACK,
  POPOUT_READY,
  setPopoutAdoptHandler,
  startPopoutDeliverListener,
} from '@/lib/popoutWindow';
import { useTabsStore } from '@/stores/tabs';

export function usePopoutWindowLifecycle(): boolean {
  const [ready, setReady] = useState(() => !isPopoutWindow());

  useEffect(() => {
    if (!isTauriRuntime() || isDragGhostWindow()) {
      return;
    }

    if (!isPopoutWindow()) {
      let unlisten = () => {};
      let cancelled = false;
      void Promise.all([
        installPopoutReturnListener(),
        installCrossWindowDropTarget(),
      ]).then((stops) => {
        if (cancelled) {
          for (const stop of stops) {
            stop();
          }
          return;
        }
        unlisten = () => {
          for (const stop of stops) {
            stop();
          }
        };
      });
      return () => {
        cancelled = true;
        unlisten();
      };
    }

    const tabId = currentPopoutTabId();
    let closeUnlisten = () => {};
    let cancelled = false;
    let adopted = false;

    setPopoutAdoptHandler((bundle) => {
      if (!tabId || bundle.tab.id !== tabId || adopted) {
        return;
      }
      adopted = true;
      adoptTabBundle(bundle);
      setReady(true);
      void emitTo(popoutOpenerLabel(), POPOUT_ACK, { tabId });
    });

    void (async () => {
      await startPopoutDeliverListener();
      if (cancelled || !tabId) {
        return;
      }
      const stopDrop = await installCrossWindowDropTarget();
      const stop = await installPopoutCloseListener();
      if (cancelled) {
        stopDrop();
        stop();
        return;
      }
      closeUnlisten = () => {
        stopDrop();
        stop();
      };
      await emitTo(popoutOpenerLabel(), POPOUT_READY, { tabId });
    })();

    const unsub = useTabsStore.subscribe((state, prev) => {
      if (isPopoutDragHeld()) {
        return;
      }
      if (prev.ids.length > 0 && state.ids.length === 0) {
        markPopoutDiscarded();
        void getCurrentWindow().destroy();
      }
    });

    return () => {
      cancelled = true;
      unsub();
      closeUnlisten();
    };
  }, []);

  return ready;
}
