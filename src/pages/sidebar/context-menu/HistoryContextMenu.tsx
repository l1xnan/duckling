import { docsAtom, runsAtom } from '@/stores/app';
import { useTabsStore, type EditorContextType } from '@/stores/tabs';
import { Trans, useLingui } from '@lingui/react/macro';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { useSetAtom } from 'jotai';
import { PropsWithChildren } from 'react';
import { toast } from 'sonner';

import { ContextMenuItem } from '@/components/custom/context-menu';
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuTrigger,
} from '@/components/custom/ui/context-menu';
import {
  summarizeSql,
  type QueryHistoryItem,
} from '@/lib/queryHistory';
import { sessionFromTablePath } from '@/lib/editorSessionContext';
import {
  createScratchEditor,
  persistEditorContent,
} from '@/lib/scratchSql';
import { getStoredDB } from '@/stores/dbList';

export function HistoryContextMenu({
  children,
  ctx,
}: PropsWithChildren<{ ctx: QueryHistoryItem }>) {
  const { t } = useLingui();
  const setItems = useSetAtom(runsAtom);
  const setDocs = useSetAtom(docsAtom);
  const append = useTabsStore((s) => s.append);
  const active = useTabsStore((s) => s.active);
  const patch = useTabsStore((s) => s.patch);
  const tabs = useTabsStore((s) => s.tabs);
  const currentId = useTabsStore((s) => s.currentId);

  const handleCopy = async () => {
    await writeText(ctx.stmt ?? '');
  };

  const handleDelete = async () => {
    setItems((prev) => (prev ?? []).filter((p) => p.id != ctx.id));
  };

  const handleOpenInEditor = () => {
    const stmt = ctx.stmt ?? '';
    if (!stmt.trim()) {
      toast.error(t`Empty SQL`);
      return;
    }
    const fromTable = sessionFromTablePath(
      ctx.dbId ? getStoredDB(ctx.dbId)?.dialect : undefined,
      ctx.tableId,
    );
    void createScratchEditor({
      dbId: ctx.dbId,
      database: fromTable.database,
      schema: ctx.schema ?? fromTable.schema,
      tableId: ctx.tableId,
      displayName: summarizeSql(stmt, 40),
      content: stmt,
    }).then(({ tab, content }) => {
      setDocs((prev) => ({ ...prev, [tab.id]: content }));
      append(tab);
      active(tab.id);
    });
  };

  const handleFillEditor = () => {
    const stmt = ctx.stmt ?? '';
    if (!stmt.trim()) {
      toast.error(t`Empty SQL`);
      return;
    }
    const current = currentId ? tabs[currentId] : undefined;
    if (current?.type === 'editor') {
      setDocs((prev) => ({ ...prev, [current.id]: stmt }));
      persistEditorContent(current, stmt);
      if (ctx.dbId && current.dbId !== ctx.dbId) {
        const fromTable = sessionFromTablePath(
          getStoredDB(ctx.dbId)?.dialect,
          ctx.tableId,
        );
        patch(current.id, {
          dbId: ctx.dbId,
          database: fromTable.database,
          schema: ctx.schema ?? fromTable.schema,
          tableId: ctx.tableId,
        } as Partial<EditorContextType>);
      }
      active(current.id);
    } else {
      handleOpenInEditor();
    }
  };

  return (
    <ContextMenu>
      <ContextMenuTrigger>{children}</ContextMenuTrigger>
      <ContextMenuContent className="w-64">
        <ContextMenuItem onSelect={handleFillEditor}>
          <Trans>Open in editor</Trans>
        </ContextMenuItem>
        <ContextMenuItem onSelect={handleOpenInEditor}>
          <Trans>Open in new editor</Trans>
        </ContextMenuItem>
        <ContextMenuItem onSelect={handleCopy}>
          <Trans>Copy</Trans>
        </ContextMenuItem>
        <ContextMenuItem onSelect={handleDelete}>
          <Trans>Delete</Trans>
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  );
}
