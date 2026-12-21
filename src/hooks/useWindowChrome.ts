import { useEffect } from 'react';

import { applyWindowChrome } from '@/lib/windowChrome';
import {
  resolveWindowChrome,
  useSettingStore,
} from '@/stores/setting';

export function useWindowChrome() {
  const mode = useSettingStore((s) => resolveWindowChrome(s.window_chrome));

  useEffect(() => {
    void applyWindowChrome(mode);
  }, [mode]);

  useEffect(() => {
    const unsub = useSettingStore.persist.onFinishHydration((state) => {
      void applyWindowChrome(resolveWindowChrome(state.window_chrome));
    });
    return unsub;
  }, []);

  return mode;
}
