import './app/globals.css';
import './styles.css';

import { isDragGhostWindow } from '@/lib/popoutLocation';

function markClassicScrollbars() {
  const probe = document.createElement('div');
  probe.style.cssText =
    'position:absolute;top:-9999px;width:100px;height:100px;overflow:scroll;visibility:hidden';
  document.documentElement.appendChild(probe);
  const takesSpace = probe.offsetWidth - probe.clientWidth > 0;
  probe.remove();
  document.documentElement.classList.toggle('classic-scrollbars', takesSpace);
}

markClassicScrollbars();

if (isDragGhostWindow()) {
  void import('@/components/DragGhostChip').then(({ mountDragGhost }) => {
    mountDragGhost();
  });
} else {
  void import('./boot').then(({ bootApp }) => {
    bootApp();
  });
}
