import { attachConsole } from '@tauri-apps/plugin-log';
import React from 'react';
import ReactDOM from 'react-dom/client';

import dayjs from 'dayjs';
import timezone from 'dayjs/plugin/timezone';
import utc from 'dayjs/plugin/utc';
import App from './App';

import '@/init-monaco';
import '@/init-theme';
import { setupI18n } from '@/i18n';
import { applyStoredWindowChrome } from '@/lib/windowChrome';

export function bootApp() {
  dayjs.extend(utc);
  dayjs.extend(timezone);

  (async () => {
    const detach = await attachConsole();
    detach();
  })();

  document.oncontextmenu = function () {
    return false;
  };

  applyStoredWindowChrome();

  void (async () => {
    await setupI18n();
    ReactDOM.createRoot(document.getElementById('root') as HTMLElement).render(
      <React.StrictMode>
        <App />
      </React.StrictMode>,
    );
  })();
}
