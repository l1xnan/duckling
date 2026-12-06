import { useEffect, useRef } from 'react';

import { resolveSchemaRefreshMinutes } from '@/lib/schemaRefresh';
import { useDBListStore } from '@/stores/dbList';

/** Reload each connection's catalog on its saved interval. `0` stays idle. */
export function useSchemaRefresh() {
  const scheduleKey = useDBListStore((s) =>
    s.dbList
      .map(
        (db) =>
          `${db.id}:${resolveSchemaRefreshMinutes(db.schemaRefreshMinutes)}`,
      )
      .join('|'),
  );
  const inFlight = useRef(new Set<string>());

  useEffect(() => {
    const timers: number[] = [];
    for (const db of useDBListStore.getState().dbList) {
      const minutes = resolveSchemaRefreshMinutes(db.schemaRefreshMinutes);
      if (minutes <= 0) {
        continue;
      }
      const id = db.id;
      const handle = window.setInterval(() => {
        if (inFlight.current.has(id)) {
          return;
        }
        const latest = useDBListStore
          .getState()
          .dbList.find((item) => item.id === id);
        if (!latest?.config || latest.loading) {
          return;
        }
        inFlight.current.add(id);
        void useDBListStore
          .getState()
          .updateByConfig(id, latest.config, { silent: true })
          .finally(() => {
            inFlight.current.delete(id);
          });
      }, minutes * 60_000);
      timers.push(handle);
    }
    return () => {
      for (const handle of timers) {
        window.clearInterval(handle);
      }
    };
  }, [scheduleKey]);
}
