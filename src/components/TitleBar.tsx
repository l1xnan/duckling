import { useLingui } from '@lingui/react/macro';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { useSetAtom } from 'jotai';
import {
  CopyIcon,
  FilePlusIcon,
  MinusIcon,
  MoonIcon,
  PanelLeftIcon,
  SearchIcon,
  SettingsIcon,
  SquareIcon,
  SunIcon,
  XIcon,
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
import { isMacWindowChrome, resolveTitleBarEditorTarget } from '@/lib/windowChrome';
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
  children,
}: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  children: React.ReactNode;
}) {
  return (
    <TooltipProvider>
      <Tooltip>
        <TooltipTrigger
          render={
            <Button
              type="button"
              variant="ghost"
              size="icon"
              className="titlebar-no-drag size-7 rounded-md"
              aria-label={label}
              disabled={disabled}
              onClick={onClick}
            >
              {children}
            </Button>
          }
        />
        <TooltipContent side="bottom" sideOffset={6}>
          {label}
        </TooltipContent>
      </Tooltip>
    </TooltipProvider>
  );
}

function WindowControls({
  maximized,
}: {
  maximized: boolean;
}) {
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
        className="inline-flex w-11 items-center justify-center text-muted-foreground hover:bg-muted hover:text-foreground"
        aria-label={t`Minimize`}
        onClick={() => run(() => getCurrentWindow().minimize())}
      >
        <MinusIcon className="size-3.5" />
      </button>
      <button
        type="button"
        className="inline-flex w-11 items-center justify-center text-muted-foreground hover:bg-muted hover:text-foreground"
        aria-label={maximized ? t`Restore` : t`Maximize`}
        onClick={() => run(() => getCurrentWindow().toggleMaximize())}
      >
        {maximized ? (
          <CopyIcon className="size-3" />
        ) : (
          <SquareIcon className="size-3" />
        )}
      </button>
      <button
        type="button"
        className="inline-flex w-11 items-center justify-center text-muted-foreground hover:bg-destructive hover:text-white"
        aria-label={t`Close`}
        onClick={() => run(() => getCurrentWindow().close())}
      >
        <XIcon className="size-3.5" />
      </button>
    </div>
  );
}

export function TitleBar() {
  const { t } = useLingui();
  const chrome = useWindowChrome();
  const theme = useTheme();
  const popout = isPopoutWindow();
  const mac = isMacWindowChrome();
  const setOpenAnythingOpen = useSetAtom(openAnythingOpenAtom);
  const setSettingsOpen = useSetAtom(settingsOpenAtom);
  const setDocs = useSetAtom(docsAtom);
  const selectedDbId = useSelectedNodeStore((s) => s.selectedNode?.dbId);
  const dbList = useDBListStore((s) => s.dbList);
  const updateTab = useTabsStore((s) => s.update);
  const currentTab = useTabsStore((s) =>
    s.currentId ? s.tabs[s.currentId] : undefined,
  );
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!isTauriRuntime() || chrome !== 'custom') {
      return;
    }
    const win = getCurrentWindow();
    let unlisten: (() => void) | undefined;
    const sync = () => {
      void win.isMaximized().then(setMaximized).catch(() => undefined);
    };
    sync();
    void win.onResized(() => {
      sync();
    }).then((fn) => {
      unlisten = fn;
    });
    return () => {
      unlisten?.();
    };
  }, [chrome]);

  if (chrome !== 'custom') {
    return null;
  }

  const editorTarget = resolveTitleBarEditorTarget(selectedDbId, dbList);
  const title = currentTab?.displayName
    ? `${currentTab.displayName} — Duckling`
    : 'Duckling';
  const sidebarShortcut = formatHotkey(getHotkey('sidebar.toggle'));
  const openAnythingShortcut = formatHotkey(getHotkey('openAnything'));
  const editorShortcut = formatHotkey(getHotkey('connection.editor'));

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
      className="flex h-9 shrink-0 items-stretch border-b bg-background text-foreground select-none"
    >
      {mac ? <div className="w-[72px] shrink-0" data-tauri-drag-region /> : null}
      <div
        className="titlebar-drag flex min-w-0 items-center gap-2 px-2"
        data-tauri-drag-region
      >
        <img
          src="/logo.png"
          alt=""
          className="size-4 shrink-0 rounded-sm"
          data-tauri-drag-region
        />
        <span
          className="truncate text-xs font-medium"
          data-tauri-drag-region
        >
          {title}
        </span>
      </div>
      <div className="titlebar-no-drag flex items-center gap-0.5 px-1">
        {popout ? null : (
          <TitleBarButton
            label={t`Toggle sidebar (${sidebarShortcut})`}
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
            label={t`New SQL editor (${editorShortcut})`}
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
      <div
        className="titlebar-drag min-w-8 flex-1"
        data-tauri-drag-region
        onDoubleClick={() => {
          if (!isTauriRuntime() || isMacWindowChrome()) return;
          void getCurrentWindow().toggleMaximize();
        }}
      />
      {mac ? null : <WindowControls maximized={maximized} />}
    </header>
  );
}
