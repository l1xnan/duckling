import {
  DropdownMenu,
  DropdownMenuItem,
  DropdownMenuLabel,
} from '@/components/custom/dropdown-menu';
import { TooltipButton } from '@/components/custom/tooltip';
import { Trans, useLingui } from '@lingui/react/macro';

import { Stack, ToolbarBox, ToolbarContainer } from '@/components/Toolbar';

import {
  AlignLeftIcon,
  BookmarkPlusIcon,
  BracesIcon,
  ListPlusIcon,
  PlayIcon,
  SaveIcon,
  TextSelectIcon,
} from 'lucide-react';

import { getTypeIcon } from '@/components/custom/Icons';
import {
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuSeparator,
} from '@/components/custom/ui/dropdown-menu';
import { TooltipContent } from '@/components/ui/tooltip';
import { formatHotkey, getHotkey } from '@/hotkeys';
import type { EditorSessionNamespace } from '@/lib/editorSessionContext';
import { DBType, DialectType, useDBListStore } from '@/stores/dbList';
import { IconArrowsSplit, IconInfinity, IconInfinityOff } from '@tabler/icons-react';
import React from 'react';

const tooltipProps = {
  side: 'bottom',
  align: 'start',
  sideOffset: 5,
  alignOffset: 5,
  className: 'font-mono text-xs',
} as React.ComponentProps<typeof TooltipContent>;

function CteRunMark({ visible }: { visible: boolean }) {
  if (!visible) {
    return null;
  }
  return (
    <span
      aria-hidden
      className="pointer-events-none absolute -right-0.5 -bottom-px rounded-[1px] bg-primary px-px text-[6px] font-mono font-semibold leading-none text-primary-foreground"
    >
      CTE
    </span>
  );
}

export function EditorToolbar({
  onClick,
  session,
  sessionDialect,
  onHasLimit,
  hasLimit,
  onSplitStatements,
  splitStatements,
  setSession,
  sessionNamespace,
  onDatabaseChange,
  onSchemaChange,
  onFormat,
  canFormatSelection = false,
  onBookmark,
  onExplain,
  onInsertVarsTemplate,
  onSave,
  canSave = false,
  dirty = false,
  runCteName,
}: {
  onClick: (action?: string) => void;
  onHasLimit: (limit: boolean) => void;
  session?: string;
  sessionDialect?: DialectType;
  hasLimit?: boolean;
  onSplitStatements?: (enabled: boolean) => void;
  splitStatements?: boolean;
  setSession: (s: DBType) => void;
  sessionNamespace?: EditorSessionNamespace;
  onDatabaseChange?: (database: string) => void;
  onSchemaChange?: (schema: string) => void;
  onFormat?: (scope: 'document' | 'selection') => void;
  canFormatSelection?: boolean;
  onBookmark?: () => void;
  onExplain?: (analyze?: boolean) => void;
  onInsertVarsTemplate?: () => void;
  onSave?: () => void;
  canSave?: boolean;
  dirty?: boolean;
  runCteName?: string | null;
}) {
  const { t } = useLingui();

  return (
    <ToolbarContainer>
      <ToolbarBox>
        <Stack>
          <TooltipButton
            className={
              runCteName ? 'relative overflow-visible text-primary' : 'text-green-900'
            }
            active={!!runCteName}
            tooltip={
              runCteName
                ? t`Run CTE ${runCteName} (${formatHotkey(getHotkey('editor.run'))})`
                : t`Run (${formatHotkey(getHotkey('editor.run'))})`
            }
            onClick={() => onClick()}
          >
            <span className="relative inline-flex size-4 [&>svg]:size-4">
              <PlayIcon />
              <CteRunMark visible={!!runCteName} />
            </span>
          </TooltipButton>
          <TooltipButton
            className={
              runCteName ? 'relative overflow-visible text-primary' : 'text-green-900'
            }
            active={!!runCteName}
            tooltip={
              runCteName
                ? t`Run CTE ${runCteName} in new tab (${formatHotkey(getHotkey('editor.runNewTab'))})`
                : t`Run in new tab (${formatHotkey(getHotkey('editor.runNewTab'))})`
            }
            onClick={() => onClick('new')}
          >
            <span className="relative inline-flex size-4 [&>svg]:size-4">
              <ListPlusIcon />
              <CteRunMark visible={!!runCteName} />
            </span>
          </TooltipButton>

          <TooltipButton
            onClick={() => {
              onHasLimit(!hasLimit);
            }}
            tooltip={hasLimit ? t`limit 500` : t`not limit`}
            tooltipProps={tooltipProps}
          >
            {hasLimit ? <IconInfinityOff /> : <IconInfinity />}
          </TooltipButton>

          {onSplitStatements ? (
            <TooltipButton
              className={splitStatements ? 'text-primary' : undefined}
              onClick={() => onSplitStatements(!splitStatements)}
              tooltip={
                splitStatements
                  ? t`Statement split: current statement`
                  : t`Statement split: entire buffer`
              }
              tooltipProps={tooltipProps}
            >
              <IconArrowsSplit />
            </TooltipButton>
          ) : null}

          <TooltipButton
            tooltip={t`Format document (${formatHotkey(getHotkey('editor.format'))})`}
            tooltipProps={tooltipProps}
            onClick={() => onFormat?.('document')}
          >
            <AlignLeftIcon fontSize="inherit" />
          </TooltipButton>
          <TooltipButton
            tooltip={t`Format selection (${formatHotkey(getHotkey('editor.formatSelection'))})`}
            tooltipProps={tooltipProps}
            disabled={!canFormatSelection}
            onClick={() => onFormat?.('selection')}
          >
            <TextSelectIcon fontSize="inherit" />
          </TooltipButton>
          {onExplain ? (
            <TooltipButton
              tooltip={t`EXPLAIN`}
              tooltipProps={tooltipProps}
              onClick={() => onExplain(false)}
            >
              <span className="text-[10px] font-mono font-semibold px-0.5">EX</span>
            </TooltipButton>
          ) : null}
          {onInsertVarsTemplate ? (
            <TooltipButton
              tooltip={t`Insert @vars template`}
              tooltipProps={tooltipProps}
              onClick={() => onInsertVarsTemplate()}
            >
              <BracesIcon fontSize="inherit" />
            </TooltipButton>
          ) : null}
          {onBookmark ? (
            <TooltipButton
              tooltip={t`Bookmark SQL`}
              tooltipProps={tooltipProps}
              onClick={onBookmark}
            >
              <BookmarkPlusIcon fontSize="inherit" />
            </TooltipButton>
          ) : null}
          {canSave ? (
            <TooltipButton
              tooltip={
                dirty
                  ? t`Save (${formatHotkey(getHotkey('editor.save'))})`
                  : t`Saved`
              }
              tooltipProps={tooltipProps}
              disabled={!dirty}
              onClick={() => onSave?.()}
            >
              <SaveIcon fontSize="inherit" />
            </TooltipButton>
          ) : null}
        </Stack>
        <Stack>
          <Connection
            content={session}
            dialect={sessionDialect}
            setSession={setSession}
          />
          {sessionNamespace?.showDatabase ? (
            <NamespacePicker
              label={t`Database`}
              value={sessionNamespace.database}
              options={sessionNamespace.databases}
              onSelect={onDatabaseChange}
            />
          ) : null}
          {sessionNamespace?.showSchema ? (
            <NamespacePicker
              label={t`Schema`}
              value={sessionNamespace.schema}
              options={sessionNamespace.schemas}
              onSelect={onSchemaChange}
            />
          ) : null}
        </Stack>
      </ToolbarBox>
    </ToolbarContainer>
  );
}

export interface DropdownProps {
  content?: string;
  dialect?: DialectType;
  setSession: (s: DBType) => void;
}

function NamespacePicker({
  label,
  value,
  options,
  onSelect,
}: {
  label: string;
  value?: string;
  options: string[];
  onSelect?: (value: string) => void;
}) {
  const display = value ?? label;
  return (
    <DropdownMenu
      content={
        <span className="min-w-0 truncate" title={`${label}: ${display}`}>
          {display}
        </span>
      }
    >
      <DropdownMenuContent className="w-full">
        <DropdownMenuGroup>
          <DropdownMenuLabel>{label}</DropdownMenuLabel>
          <DropdownMenuSeparator />
          {options.map((item) => (
            <DropdownMenuItem
              key={item}
              className="gap-2"
              onSelect={() => {
                onSelect?.(item);
              }}
            >
              <span className="min-w-0 truncate">{item}</span>
            </DropdownMenuItem>
          ))}
        </DropdownMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

export default function Connection({
  content,
  dialect,
  setSession,
}: DropdownProps) {
  const { t } = useLingui();
  const dbList = useDBListStore((s) => s.dbList);
  const label = content ?? t`unknown`;
  const sessionIcon = dialect
    ? (getTypeIcon(dialect) ?? getTypeIcon('root'))
    : null;

  return (
    <DropdownMenu
      content={
        <span className="flex min-w-0 items-center gap-1.5">
          {sessionIcon ? (
            <span className="flex shrink-0 items-center [&_svg]:size-3.5">
              {sessionIcon}
            </span>
          ) : null}
          <span className="min-w-0 truncate">{label}</span>
        </span>
      }
    >
      <DropdownMenuContent className="w-full">
        <DropdownMenuGroup>
          <DropdownMenuLabel>
            <Trans>Session</Trans>
          </DropdownMenuLabel>
          <DropdownMenuSeparator />
          {dbList.map((item) => (
            <DropdownMenuItem
              key={item.id}
              className="gap-2"
              onSelect={() => {
                setSession(item);
              }}
            >
              <span className="flex shrink-0 items-center [&_svg]:size-4">
                {getTypeIcon(item.dialect) ?? getTypeIcon('root')}
              </span>
              <span className="min-w-0 truncate">{item.displayName}</span>
            </DropdownMenuItem>
          ))}
        </DropdownMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
