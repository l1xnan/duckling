import { Trans, useLingui } from '@lingui/react/macro';
import { writeText } from '@tauri-apps/plugin-clipboard-manager';
import { CopyIcon, RefreshCwIcon } from 'lucide-react';
import { useCallback, useEffect, useState } from 'react';
import { toast } from 'sonner';

import {
  getCliPathStatus,
  installCliPath,
  uninstallCliPath,
  type CliPathStatus,
} from '@/api';
import { Button } from '@/components/custom/ui/button';
import { buildMcpServerConfig } from '@/lib/cliMcp';

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

export function CliMcpPanel() {
  const { t } = useLingui();
  const [status, setStatus] = useState<CliPathStatus | null>(null);
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);

  const refresh = useCallback(async () => {
    setLoading(true);
    try {
      setStatus(await getCliPathStatus());
    } catch (err) {
      console.warn('getCliPathStatus failed', err);
      toast.error(t`Failed to read CLI command status`);
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  const install = async () => {
    setBusy(true);
    try {
      const next = await installCliPath();
      setStatus(next);
      toast.success(t`CLI command installed`);
    } catch (err) {
      console.warn('installCliPath failed', err);
      toast.error(t`Failed to install CLI command: ${errorMessage(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const uninstall = async () => {
    setBusy(true);
    try {
      const next = await uninstallCliPath();
      setStatus(next);
      toast.success(t`CLI command removed`);
    } catch (err) {
      console.warn('uninstallCliPath failed', err);
      toast.error(t`Failed to remove CLI command: ${errorMessage(err)}`);
    } finally {
      setBusy(false);
    }
  };

  const copyText = async (value: string, success: string) => {
    try {
      await writeText(value);
      toast.success(success);
    } catch (err) {
      console.warn('copy failed', err);
      toast.error(t`Failed to copy to clipboard`);
    }
  };

  const mcpConfig = status
    ? buildMcpServerConfig(status.mcpCommand)
    : buildMcpServerConfig('duckling');

  return (
    <div className="flex min-h-0 h-full flex-col gap-4 overflow-auto">
      <div className="space-y-1">
        <h3 className="text-sm font-medium">
          <Trans>CLI / MCP</Trans>
        </h3>
        <p className="text-muted-foreground text-xs">
          <Trans>
            Install the duckling command so terminals and MCP clients can run
            the CLI. Desktop installers do not change PATH by themselves.
          </Trans>
        </p>
      </div>

      <div className="bg-muted/40 space-y-2 rounded-md border p-3 text-xs">
        <div>
          <div className="text-muted-foreground">
            <Trans>Current program</Trans>
          </div>
          <div className="font-mono break-all">
            {status?.exePath ?? '—'}
          </div>
        </div>
        <div>
          <div className="text-muted-foreground">
            <Trans>Command status</Trans>
          </div>
          <div>
            {status?.available ? (
              <Trans>duckling is available on PATH</Trans>
            ) : (
              <Trans>duckling is not available on PATH</Trans>
            )}
          </div>
        </div>
        {status?.resolvedPath ? (
          <div>
            <div className="text-muted-foreground">
              <Trans>Resolved command</Trans>
            </div>
            <div className="font-mono break-all">{status.resolvedPath}</div>
          </div>
        ) : null}
        {status?.shimPath ? (
          <div>
            <div className="text-muted-foreground">
              <Trans>Command link</Trans>
            </div>
            <div className="font-mono break-all">{status.shimPath}</div>
          </div>
        ) : null}
        {status?.pathEntry ? (
          <div>
            <div className="text-muted-foreground">
              <Trans>PATH entry</Trans>
            </div>
            <div className="font-mono break-all">{status.pathEntry}</div>
          </div>
        ) : null}
      </div>

      {status?.conflictPath ? (
        <p className="text-xs text-amber-700 dark:text-amber-400">
          <Trans>
            Another duckling command is already on PATH: {status.conflictPath}
          </Trans>
        </p>
      ) : null}

      {status?.pathHint ? (
        <p className="text-muted-foreground text-xs">
          <Trans>
            Add this directory to PATH, then open a new terminal:
          </Trans>{' '}
          <span className="font-mono break-all">{status.pathHint}</span>
        </p>
      ) : null}

      {status?.available ? (
        <p className="text-muted-foreground text-xs">
          <Trans>
            Open a new terminal, Cursor, or Claude session after changing PATH.
          </Trans>
        </p>
      ) : (
        <p className="text-muted-foreground text-xs">
          <Trans>
            MCP clients can also use the absolute program path below without
            changing PATH.
          </Trans>
        </p>
      )}

      {status?.systemManaged ? (
        <p className="text-muted-foreground text-xs">
          <Trans>
            This install already provides duckling through the system package.
          </Trans>
        </p>
      ) : null}

      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          size="sm"
          onClick={() => void install()}
          disabled={busy || loading || status?.available === true}
        >
          <Trans>Install command</Trans>
        </Button>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onClick={() => void uninstall()}
          disabled={
            busy || loading || !status?.managed || status.systemManaged
          }
        >
          <Trans>Remove command</Trans>
        </Button>
        <Button
          type="button"
          variant="secondary"
          size="sm"
          onClick={() => void refresh()}
          disabled={loading || busy}
        >
          <RefreshCwIcon className="size-3.5" />
          <Trans>Refresh</Trans>
        </Button>
      </div>

      <div className="space-y-2">
        <div className="text-sm font-medium">
          <Trans>MCP config</Trans>
        </div>
        <pre className="bg-muted/40 overflow-auto rounded-md border p-3 font-mono text-xs">
          {mcpConfig}
        </pre>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            variant="secondary"
            size="sm"
            onClick={() =>
              void copyText(mcpConfig, t`MCP config copied`)
            }
          >
            <CopyIcon className="size-3.5" />
            <Trans>Copy MCP config</Trans>
          </Button>
          <Button
            type="button"
            variant="secondary"
            size="sm"
            disabled={!status?.exePath}
            onClick={() =>
              void copyText(status?.exePath ?? '', t`Program path copied`)
            }
          >
            <CopyIcon className="size-3.5" />
            <Trans>Copy program path</Trans>
          </Button>
        </div>
      </div>
    </div>
  );
}
