import { useLingui } from '@lingui/react/macro';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useAtomValue, useSetAtom } from 'jotai';
import {
  FilePlusIcon,
  MoonIcon,
  PanelLeftIcon,
  SearchIcon,
  SettingsIcon,
  SunIcon,
} from 'lucide-react';
import { useEffect, useState } from 'react';
import { toast } from 'sonner';

import { Button } from '@/components/custom/ui/button';
import {
  Tooltip,
  TooltipContent,
  TooltipProvider,
  TooltipTrigger,
} from '@/components/ui/tooltip';
import { useTheme } from '@/hooks/theme-provider';
import { useWindowChrome } from '@/hooks/useWindowChrome';
import { formatHotkey, getHotkey } from '@/hotkeys';
import { isPopoutWindow, isTauriRuntime } from '@/lib/popoutLocation';
import { createScratchEditor } from '@/lib/scratchSql';
import { toggleDatabaseSidebar } from '@/lib/sidebarToggle';
import { cn } from '@/lib/utils';
import {
  formatWindowTitle,
  isMacWindowChrome,
  resolveTitleBarEditorTarget,
} from '@/lib/windowChrome';
import { activePanelsAtom } from '@/pages/sidebar/aside';
import { docsAtom } from '@/stores/app';
import { useDBListStore, useSelectedNodeStore } from '@/stores/dbList';
import { openAnythingOpenAtom } from '@/stores/openAnything';
import { settingsOpenAtom } from '@/stores/settingsDialog';
import { useTabsStore } from '@/stores/tabs';
import { isDarkTheme } from '@/utils';

function TitleBarButton({
  label,
  onClick,
  disabled,
  active,
  children,
}: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  active?: boolean;
  children: React.ReactNode;
}) {
  return (
    <TooltipProvider delay={400}>
      <Tooltip>
        <TooltipTrigger
          render={
            <span className="titlebar-no-drag inline-flex">
              <Button
                type="button"
                variant="ghost"
                size="icon"
                className={cn(
                  'size-7 rounded-md focus-visible:ring-2',
                  active ? 'bg-muted' : '',
                )}
                aria-label={label}
                aria-pressed={active}
                disabled={disabled}
                onClick={onClick}
              >
                {children}
              </Button>
            </span>
          }
        />
        <TooltipContent side="bottom" sideOffset={6}>
          {label}
        </TooltipContent>
      </Tooltip>
    </TooltipProvider>
  );
}

function CaptionIcon({ kind }: { kind: 'minimize' | 'maximize' | 'restore' | 'close' }) {
  if (kind === 'minimize') {
    return (
      <svg viewBox="0 0 10 10" className="size-2.5" aria-hidden>
        <path d="M1 5h8" stroke="currentColor" strokeWidth="1.2" />
      </svg>
    );
  }
  if (kind === 'maximize') {
    return (
      <svg viewBox="0 0 10 10" className="size-2.5" aria-hidden>
        <rect x="1.2" y="1.2" width="7.6" height="7.6" fill="none" stroke="currentColor" strokeWidth="1.2" />
      </svg>
    );
  }
  if (kind === 'restore') {
    return (
      <svg viewBox="0 0 10 10" className="size-2.5" aria-hidden>
        <path d="M3 1.4h5.6V7" fill="none" stroke="currentColor" strokeWidth="1.2" />
        <rect x="1.2" y="3" width="5.8" height="5.8" fill="none" stroke="currentColor" strokeWidth="1.2" />
      </svg>
    );
  }
  return (
    <svg viewBox="0 0 10 10" className="size-2.5" aria-hidden>
      <path d="M1.6 1.6l6.8 6.8M8.4 1.6L1.6 8.4" stroke="currentColor" strokeWidth="1.2" />
    </svg>
  );
}

function WindowControls({ maximized }: { maximized: boolean }) {
  const { t } = useLingui();

  const run = (action: () => Promise<void>) => {
    if (!isTauriRuntime()) return;
    void action().catch((error) => {
      console.warn('window control failed', error);
    });
  };

  return (
    <div className="titlebar-no-drag flex h-full items-stretch">
      <button
        type="button"
        className="titlebar-caption inline-flex items-center justify-center text-muted-foreground hover:text-foreground focus-visible:ring-2"
        aria-label={t`Minimize`}
        onClick={() => run(() => getCurrentWindow().minimize())}
      >
        <CaptionIcon kind="minimize" />
      </button>
      <button
        type="button"
        className="titlebar-caption inline-flex items-center justify-center text-muted-foreground hover:text-foreground focus-visible:ring-2"
        aria-label={maximized ? t`Restore` : t`Maximize`}
        onClick={() => run(() => getCurrentWindow().toggleMaximize())}
      >
        <CaptionIcon kind={maximized ? 'restore' : 'maximize'} />
      </button>
      <button
        type="button"
        className="titlebar-caption titlebar-caption-close inline-flex items-center justify-center text-muted-foreground focus-visible:ring-2"
        aria-label={t`Close`}
        onClick={() => run(() => getCurrentWindow().close())}
      >
        <CaptionIcon kind="close" />
      </button>
    </div>
  );
}

async function toggleMaximizeFromTitleBar() {
  if (!isTauriRuntime() || isMacWindowChrome()) return;
  try {
    await getCurrentWindow().toggleMaximize();
  } catch (error) {
    console.warn('toggleMaximize failed', error);
  }
}

export function TitleBar() {
  const { t } = useLingui();
  const chrome = useWindowChrome();
  const theme = useTheme();
  const popout = isPopoutWindow();
  const mac = isMacWindowChrome();
  const tauri = isTauriRuntime();
  const setOpenAnythingOpen = useSetAtom(openAnythingOpenAtom);
  const setSettingsOpen = useSetAtom(settingsOpenAtom);
  const setDocs = useSetAtom(docsAtom);
  const activePanels = useAtomValue(activePanelsAtom);
  const selectedDbId = useSelectedNodeStore((s) => s.selectedNode?.dbId);
  const dbList = useDBListStore((s) => s.dbList);
  const updateTab = useTabsStore((s) => s.update);
  const currentTab = useTabsStore((s) =>
    s.currentId ? s.tabs[s.currentId] : undefined,
  );
  const [maximized, setMaximized] = useState(false);
  const [focused, setFocused] = useState(true);
  const [fullscreen, setFullscreen] = useState(false);

  const title = formatWindowTitle(currentTab?.displayName);
  const sidebarOpen = activePanels.left != null || activePanels.right != null;

  useEffect(() => {
    document.title = title;
    if (!tauri) return;
    void getCurrentWindow()
      .setTitle(title)
      .catch((error) => {
        console.warn('setTitle failed', error);
      });
  }, [tauri, title]);

  useEffect(() => {
    if (!tauri || chrome !== 'custom') {
      return;
    }
    const win = getCurrentWindow();
    let unlistenResize: (() => void) | undefined;
    let unlistenFocus: (() => void) | undefined;
    const sync = () => {
      void win.isMaximized().then(setMaximized).catch(() => undefined);
      void win.isFullscreen().then(setFullscreen).catch(() => undefined);
      void win.isFocused().then(setFocused).catch(() => undefined);
    };
    sync();
    void win.onResized(() => {
      sync();
    }).then((fn) => {
      unlistenResize = fn;
    });
    void win.onFocusChanged(({ payload }) => {
      setFocused(payload);
    }).then((fn) => {
      unlistenFocus = fn;
    });
    return () => {
      unlistenResize?.();
      unlistenFocus?.();
    };
  }, [chrome, tauri]);

  if (chrome !== 'custom' || fullscreen) {
    return null;
  }

  const editorTarget = resolveTitleBarEditorTarget(selectedDbId, dbList);
  const sidebarShortcut = formatHotkey(getHotkey('sidebar.toggle'));
  const openAnythingShortcut = formatHotkey(getHotkey('openAnything'));
  const editorShortcut = formatHotkey(getHotkey('connection.editor'));
  const newEditorLabel = editorTarget
    ? t`New SQL editor (${editorShortcut})`
    : t`Connect a database to open a SQL editor`;

  const openScratchEditor = async () => {
    if (!editorTarget) {
      toast.error(t`Connect a database to open a SQL editor`);
      return;
    }
    try {
      const { tab, content } = await createScratchEditor({
        dbId: editorTarget.dbId,
        displayName: editorTarget.displayName,
      });
      setDocs((prev) => ({ ...prev, [tab.id]: content }));
      updateTab(tab);
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      toast.error(t`Failed to open SQL editor: ${message}`);
    }
  };

  return (
    <header
      role="banner"
      className={cn(
        'relative flex shrink-0 items-stretch border-b bg-background text-foreground select-none',
        mac ? 'h-9' : 'h-8',
        focused ? '' : 'titlebar-inactive',
      )}
    >
      {mac ? <div className="w-[78px] shrink-0" data-tauri-drag-region /> : null}
      <div
        className="titlebar-drag flex min-w-0 items-center gap-2 px-2"
        data-tauri-drag-region
        onDoubleClick={() => {
          void toggleMaximizeFromTitleBar();
        }}
      >
        <img
          src="/logo.png"
          alt=""
          className="size-4 shrink-0 rounded-sm"
          data-tauri-drag-region
          onDoubleClick={(event) => {
            event.stopPropagation();
            if (!tauri || mac) return;
            void getCurrentWindow().close();
          }}
        />
        <span
          className={cn(
            'truncate text-xs font-medium',
            mac ? 'mx-auto text-center' : '',
          )}
          data-tauri-drag-region
        >
          {title}
        </span>
      </div>
      <div className="titlebar-no-drag flex items-center gap-0.5 px-1">
        {popout ? null : (
          <TitleBarButton
            label={t`Toggle sidebar (${sidebarShortcut})`}
            active={sidebarOpen}
            onClick={() => toggleDatabaseSidebar()}
          >
            <PanelLeftIcon className="size-3.5" />
          </TitleBarButton>
        )}
        <TitleBarButton
          label={t`Open anything (${openAnythingShortcut})`}
          onClick={() => setOpenAnythingOpen(true)}
        >
          <SearchIcon className="size-3.5" />
        </TitleBarButton>
        {popout ? null : (
          <TitleBarButton
            label={newEditorLabel}
            disabled={!editorTarget}
            onClick={() => {
              void openScratchEditor();
            }}
          >
            <FilePlusIcon className="size-3.5" />
          </TitleBarButton>
        )}
        <TitleBarButton
          label={isDarkTheme(theme) ? t`Light theme` : t`Dark theme`}
          onClick={() => {
            theme.setTheme(isDarkTheme(theme) ? 'light' : 'dark');
          }}
        >
          {isDarkTheme(theme) ? (
            <MoonIcon className="size-3.5" />
          ) : (
            <SunIcon className="size-3.5" />
          )}
        </TitleBarButton>
        <TitleBarButton
          label={t`Settings`}
          onClick={() => setSettingsOpen(true)}
        >
          <SettingsIcon className="size-3.5" />
        </TitleBarButton>
      </div>
      <div className="pointer-events-none absolute inset-0 hidden items-center justify-center md:flex">
        <button
          type="button"
          className="titlebar-no-drag pointer-events-auto flex h-6 w-[min(24rem,calc(100vw-22rem))] items-center gap-2 rounded-md border bg-muted/40 px-2 text-xs text-muted-foreground hover:bg-muted"
          onClick={() => setOpenAnythingOpen(true)}
        >
          <SearchIcon className="size-3.5 shrink-0" />
          <span className="truncate">{t`Search Duckling`}</span>
          <span className="ml-auto shrink-0 font-mono text-[10px]">
            {openAnythingShortcut}
          </span>
        </button>
      </div>
      <div
        className="titlebar-drag min-w-8 flex-1"
        data-tauri-drag-region
        onDoubleClick={() => {
          void toggleMaximizeFromTitleBar();
        }}
      />
      {mac || !tauri ? null : <WindowControls maximized={maximized} />}
    </header>
  );
}
