import { atomStore } from '@/stores';
import { activePanelsAtom } from '@/pages/sidebar/aside';
import { getSidebarLayout, resolvePanelSide } from '@/stores/setting';

export function toggleDatabaseSidebar() {
  atomStore.set(activePanelsAtom, (prev) => {
    const layout = getSidebarLayout();
    const side = resolvePanelSide(layout.panelSides, 'database', layout.side);
    return {
      ...prev,
      [side]: prev[side] === 'database' ? null : 'database',
    };
  });
}
