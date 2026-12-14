import ReactDOM from 'react-dom/client';

import { dragGhostNameFromLocation } from '@/lib/popoutLocation';

export function mountDragGhost() {
  document.oncontextmenu = () => false;
  const name = dragGhostNameFromLocation();
  ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
    <div className="flex h-screen w-screen items-center overflow-hidden border border-border bg-popover px-2 text-xs text-popover-foreground">
      <span className="truncate">{name}</span>
    </div>,
  );
}
