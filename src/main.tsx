import { attachConsole } from '@tauri-apps/plugin-log';
import React from 'react';
import ReactDOM from 'react-dom/client';

import dayjs from 'dayjs';
import timezone from 'dayjs/plugin/timezone';
import utc from 'dayjs/plugin/utc';
import App from './App';
import './app/globals.css';
import './styles.css';

import '@/init-monaco';
import '@/init-theme';
import { setupI18n } from '@/i18n';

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

dayjs.extend(utc);
dayjs.extend(timezone);

// with LogTarget::Webview enabled this function will print logs to the browser console
(async () => {
  const detach = await attachConsole();
  detach();
})();

// disable right-click context menu
document.oncontextmenu = function () {
  return false;
};

void (async () => {
  await setupI18n();
  ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
    <React.StrictMode>
      <App />
    </React.StrictMode>,
  );
})();
