import { Trans, useLingui } from '@lingui/react/macro';
import { IconDatabasePlus } from '@tabler/icons-react';
import * as dialog from '@tauri-apps/plugin-dialog';
import { FolderArchive, RefreshCw } from 'lucide-react';
import { useEffect, useMemo, useState } from 'react';
import { useForm, UseFormReturn } from 'react-hook-form';

import { listDatabases, listSshConfigHosts, SshConfigHost, testConnection } from '@/api';
import { Dialog } from '@/components/custom/Dialog';
import {
  ClickhouseIcon,
  DuckdbIcon,
  MySqlIcon,
  PostgresIcon,
  QuackIcon,
  SqliteIcon,
} from '@/components/custom/Icons';
import { PasswordInput } from '@/components/custom/PasswordInput';
import { TooltipButton } from '@/components/custom/tooltip';
import { Button } from '@/components/custom/ui/button';
import { ButtonGroup } from '@/components/ui/button-group';
import { Checkbox } from '@/components/ui/checkbox';
import { DialogClose, DialogFooter } from '@/components/custom/ui/dialog';
import {
  Form,
  FormControl,
  FormDescription,
  FormField,
  FormItem,
  FormLabel,
  FormMessage,
} from '@/components/custom/ui/form';
import { Input } from '@/components/custom/ui/input';
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/custom/ui/select';
import { Switch } from '@/components/ui/switch';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/custom/ui/tabs';
import {
  defaultPortFor,
  isServerDialect,
} from '@/lib/dialects';
import { resolveSchemaRefreshMinutes } from '@/lib/schemaRefresh';
import { DialectConfig, DialectType, useDBListStore } from '@/stores/dbList';
import { useSshProfileStore } from '@/stores/sshProfileList';
import { TreeNode } from '@/types';
import { nanoid } from 'nanoid';
import { toast } from 'sonner';

/** Form values: dialect config + optional connection display name. */
export type ConnectionFormValues = DialectConfig & {
  displayName?: string;
  visibleDatabases?: string[];
  /** Minutes between automatic catalog refreshes. `0` means off. */
  schemaRefreshMinutes?: number;
};

/** Derive a default connection name from the current form / config fields. */
export function defaultConnectionName(
  values: Partial<ConnectionFormValues> | DialectConfig | undefined,
): string {
  if (!values) {
    return 'connection';
  }
  const path =
    'path' in values && typeof values.path === 'string' ? values.path : undefined;
  if (path) {
    const base =
      path.replaceAll('\\', '/').split('/').filter(Boolean).at(-1) ?? path;
    return base || path;
  }
  const uri =
    'uri' in values && typeof values.uri === 'string' ? values.uri : undefined;
  if (uri) {
    return uri;
  }
  const host =
    'host' in values && typeof values.host === 'string' ? values.host : undefined;
  const port =
    'port' in values && typeof values.port === 'string' ? values.port : undefined;
  const database =
    'database' in values && typeof values.database === 'string'
      ? values.database
      : undefined;
  if (host) {
    const hostPort = port ? `${host}:${port}` : host;
    return database ? `${hostPort}/${database}` : hostPort;
  }
  return typeof values.dialect === 'string' ? values.dialect : 'connection';
}

export function resolveConnectionDisplayName(
  values: ConnectionFormValues,
): string {
  const custom = values.displayName?.trim();
  if (custom) {
    return custom;
  }
  return defaultConnectionName(values);
}

export function toDialectConfig(values: ConnectionFormValues): DialectConfig {
  const {
    displayName: _name,
    visibleDatabases: _visible,
    schemaRefreshMinutes: _refresh,
    ...configFields
  } = values;
  return configFields as DialectConfig;
}

export async function runConnectionTest(
  values: ConnectionFormValues,
  options?: { connectionId?: string },
): Promise<void> {
  await testConnection(toDialectConfig(values), options);
}

type DatabaseFormProps = {
  form: UseFormReturn<ConnectionFormValues>;
  handleSubmit: (values: ConnectionFormValues) => Promise<void>;
  isNew?: boolean;
  availableDatabases?: string[];
  onRefreshDatabases?: () => Promise<void>;
};

export function DatabaseForm({ form, handleSubmit, isNew = true, availableDatabases = [], onRefreshDatabases }: DatabaseFormProps) {
  const { t } = useLingui();
  const watchDialect = form.watch('dialect');
  const watchSshEnabled = form.watch('ssh_tunnel.enabled');
  const watchSshProfileId = form.watch('ssh_tunnel.profile_id');
  const watchedValues = form.watch();
  const [sshHosts, setSshHosts] = useState<SshConfigHost[]>([]);
  const [dbSearch, setDbSearch] = useState('');
  const sshProfiles = useSshProfileStore((s) => s.profiles);
  const supportsSsh = isServerDialect(watchDialect);
  const useSshProfile =
    !!watchSshProfileId && watchSshProfileId !== '__manual__';
  const selectedSshProfile = sshProfiles.find((p) => p.id === watchSshProfileId);
  const namePlaceholder = useMemo(
    () => defaultConnectionName(watchedValues),
    [watchedValues],
  );

  const getDialectIcon = (dialect: DialectType) => {
    switch (dialect) {
      case 'duckdb':
        return <DuckdbIcon className="size-4" />;
      case 'quack':
        return <QuackIcon className="size-4" />;
      case 'sqlite':
        return <SqliteIcon className="size-4" />;
      case 'mysql':
      case 'mariadb':
      case 'tidb':
        return <MySqlIcon className="size-4" />;
      case 'postgres':
      case 'cockroachdb':
        return <PostgresIcon className="size-4" />;
      case 'clickhouse':
        return <ClickhouseIcon className="size-4" />;
      case 'mssql':
      case 'mongodb':
      case 'redis':
      case 'cassandra':
      case 'elasticsearch':
        return <IconDatabasePlus className="size-4" />;
      case 'folder':
        return  <FolderArchive  className="size-4" />;
      default:
        return null;
    }
  };

  const dialectItems = useMemo(
    (): { label: string; value: DialectType }[] => [
      { label: 'DuckDB', value: 'duckdb' },
      { label: 'DuckDB(Quack)', value: 'quack' },
      { label: t`Data Folder`, value: 'folder' },
      { label: 'SQLite', value: 'sqlite' },
      { label: 'MySQL', value: 'mysql' },
      { label: t`MariaDB`, value: 'mariadb' },
      { label: t`TiDB`, value: 'tidb' },
      { label: t`CockroachDB`, value: 'cockroachdb' },
      { label: t`SQL Server`, value: 'mssql' },
      { label: t`MongoDB`, value: 'mongodb' },
      { label: t`Redis`, value: 'redis' },
      { label: t`Cassandra`, value: 'cassandra' },
      { label: t`Elasticsearch`, value: 'elasticsearch' },
      { label: 'Postgres', value: 'postgres' },
      { label: 'Clickhouse', value: 'clickhouse' },
    ],
    [t],
  );

  useEffect(() => {
    if (watchDialect === 'quack' && form.getValues('disable_ssl') === undefined) {
      form.setValue('disable_ssl', true);
    }
  }, [watchDialect, form]);

  useEffect(() => {
    if (!supportsSsh || !watchSshEnabled) {
      return;
    }

    let cancelled = false;
    listSshConfigHosts()
      .then((hosts) => {
        if (!cancelled) {
          setSshHosts(hosts);
        }
      })
      .catch(() => {
        if (!cancelled) {
          setSshHosts([]);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [supportsSsh, watchSshEnabled]);

  const applySshConfigHost = (alias: string) => {
    const opts = { shouldDirty: true, shouldTouch: true, shouldValidate: false } as const;

    if (alias === '__custom__') {
      form.setValue('ssh_tunnel.config_host', '', opts);
      return;
    }

    const host = sshHosts.find((item) => item.alias === alias);
    if (!host) {
      return;
    }

    form.setValue('ssh_tunnel.config_host', alias, opts);
    form.setValue('ssh_tunnel.host', host.host, opts);
    form.setValue('ssh_tunnel.port', String(host.port || 22), opts);
    form.setValue('ssh_tunnel.username', host.username ?? '', opts);
    form.setValue('ssh_tunnel.private_key_path', host.identity_file ?? '', opts);
  };

  return (
    <Form {...form}>
      <form
        onSubmit={form.handleSubmit(handleSubmit)}
        className="flex min-h-0 flex-1 flex-col"
      >
        <Tabs
          defaultValue="connection"
          className="flex w-full min-h-0 flex-1 flex-col gap-0"
        >
          <TabsList className="w-full shrink-0 justify-start">
            <TabsTrigger value="connection" className="flex-none px-3">
              <Trans>Connection</Trans>
            </TabsTrigger>
            {supportsSsh ? (
              <TabsTrigger value="ssh" className="flex-none px-3">
                <Trans>SSH Tunnel</Trans>
              </TabsTrigger>
            ) : null}
            {availableDatabases.length > 0 ? (
              <TabsTrigger value="databases" className="flex-none px-3">
                <Trans>Databases</Trans>
              </TabsTrigger>
            ) : null}
          </TabsList>

          <TabsContent
            value="connection"
            className="mt-4 min-h-0 flex-1 space-y-4 overflow-y-auto"
          >
            <FormField
              control={form.control}
              name="dialect"
              render={({ field }) => (
                <FormItem className="flex items-center w-[62.5%]">
                  <FormLabel className="w-1/5 mr-2 mt-2">
                    <Trans>Dialect</Trans>
                  </FormLabel>
                  <Select
                    onValueChange={(value) => {
                      field.onChange(value);
                      if (value === 'quack') {
                        form.setValue(
                          'disable_ssl',
                          form.getValues('disable_ssl') ?? true,
                        );
                      }
                      if (!isServerDialect(value)) {
                        form.setValue('ssh_tunnel', undefined, {
                          shouldDirty: false,
                        });
                      }
                      const port = defaultPortFor(value ?? undefined);
                      if (port && !form.getValues('port')) {
                        form.setValue('port', port);
                      }
                    }}
                    disabled={!isNew}
                    value={field.value ?? null}
                    items={dialectItems}
                  >
                    <FormControl className="w-4/5">
                      <SelectTrigger>
                        <SelectValue placeholder={t`Select a dialect`} />
                      </SelectTrigger>
                    </FormControl>
                    <SelectContent>
                      <SelectGroup>
                        {dialectItems.map((item) => (
                          <SelectItem
                            key={item.value}
                            value={item.value}
                            label={item.label}
                          >
                            <div className="flex items-center gap-2">
                              {getDialectIcon(item.value)}
                              {item.label}
                            </div>
                          </SelectItem>
                        ))}
                      </SelectGroup>
                    </SelectContent>
                  </Select>
                </FormItem>
              )}
            />
            <FormField
              control={form.control}
              name="displayName"
              render={({ field }) => (
                <FormItem className="flex items-center w-[62.5%]">
                  <FormLabel className="w-1/5 mr-2 mt-2">
                    <Trans>Name</Trans>
                  </FormLabel>
                  <FormControl className="w-4/5">
                    <Input
                      {...field}
                      value={field.value ?? ''}
                      placeholder={namePlaceholder}
                    />
                  </FormControl>
                  <FormMessage />
                </FormItem>
              )}
            />
            {isServerDialect(watchDialect) ? (
              <>
                <div className="flex">
                  <FormField
                    control={form.control}
                    name="host"
                    render={({ field }) => (
                      <FormItem className="flex items-center w-[62.5%]">
                        <FormLabel className="w-1/5 mr-2 mt-2">
                          <Trans>Host</Trans>
                        </FormLabel>
                        <FormControl className="w-4/5">
                          <Input {...field} />
                        </FormControl>
                        <FormMessage />
                      </FormItem>
                    )}
                  />

                  <FormField
                    control={form.control}
                    name="port"
                    render={({ field }) => (
                      <FormItem className="flex items-center w-[37.5%]">
                        <FormLabel className="ml-4">
                          <Trans>Port</Trans>
                        </FormLabel>
                        <FormControl className="w-2/3">
                          <Input {...field} />
                        </FormControl>
                        <FormMessage />
                      </FormItem>
                    )}
                  />
                </div>
                <FormField
                  control={form.control}
                  name="database"
                  render={({ field }) => (
                    <FormItem className="flex items-center w-[62.5%]">
                      <FormLabel className="w-1/5 mr-2 mt-2">
                        <Trans>Database</Trans>
                      </FormLabel>
                      <FormControl className="w-4/5">
                        <Input {...field} />
                      </FormControl>
                    </FormItem>
                  )}
                />
                <FormField
                  control={form.control}
                  name="username"
                  render={({ field }) => (
                    <FormItem className="flex items-center w-[62.5%]">
                      <FormLabel className="w-1/5 mr-2 mt-2">
                        <Trans>Username</Trans>
                      </FormLabel>
                      <FormControl className="w-4/5">
                        <Input {...field} />
                      </FormControl>
                    </FormItem>
                  )}
                />
                {watchDialect === 'postgres' || watchDialect === 'cockroachdb' ? (
                  <FormField
                    control={form.control}
                    name="ssl_mode"
                    render={({ field }) => (
                      <FormItem className="flex items-center w-[62.5%]">
                        <FormLabel className="w-1/5 mr-2 mt-2">
                          <Trans>SSL</Trans>
                        </FormLabel>
                        <Select
                          value={
                            (field.value as string | undefined) ?? 'disable'
                          }
                          onValueChange={(v) =>
                            field.onChange(
                              (typeof v === 'string' ? v : 'disable') as
                                | 'disable'
                                | 'require',
                            )
                          }
                          items={[
                            { label: t`Disable`, value: 'disable' },
                            { label: t`Require`, value: 'require' },
                          ]}
                        >
                          <FormControl className="w-4/5">
                            <SelectTrigger>
                              <SelectValue />
                            </SelectTrigger>
                          </FormControl>
                          <SelectContent>
                            <SelectGroup>
                              <SelectItem value="disable" label={t`Disable`}>
                                <Trans>Disable</Trans>
                              </SelectItem>
                              <SelectItem value="require" label={t`Require`}>
                                <Trans>Require</Trans>
                              </SelectItem>
                            </SelectGroup>
                          </SelectContent>
                        </Select>
                        <FormMessage />
                      </FormItem>
                    )}
                  />
                ) : null}
                <FormField
                  control={form.control}
                  name="password"
                  render={({ field }) => (
                    <FormItem className="flex items-center w-[62.5%]">
                      <FormLabel className="w-1/5 mr-2 mt-2">
                        <Trans>Password</Trans>
                      </FormLabel>
                      <FormControl className="w-4/5">
                        <PasswordInput
                          {...field}
                          value={field.value ?? ''}
                          placeholder={
                            isNew ? undefined : t`Leave empty to keep current`
                          }
                          autoComplete="off"
                          showToggleLabel={t`Show password`}
                          hideToggleLabel={t`Hide password`}
                        />
                      </FormControl>
                      <FormMessage />
                    </FormItem>
                  )}
                />
              </>
            ) : null}
            {watchDialect == 'quack' ? (
              <>
                <FormField
                  control={form.control}
                  name="uri"
                  render={({ field }) => (
                    <FormItem className="flex items-center w-[62.5%]">
                      <FormLabel className="w-1/5 mr-2 mt-2">URI</FormLabel>
                      <FormControl className="w-4/5">
                        <Input placeholder="quack:localhost:9494" {...field} />
                      </FormControl>
                      <FormMessage />
                    </FormItem>
                  )}
                />
                <FormField
                  control={form.control}
                  name="token"
                  render={({ field }) => (
                    <FormItem className="flex items-center w-[62.5%]">
                      <FormLabel className="w-1/5 mr-2 mt-2">
                        <Trans>Token</Trans>
                      </FormLabel>
                      <FormControl className="w-4/5">
                        <PasswordInput
                          {...field}
                          value={field.value ?? ''}
                          placeholder={
                            isNew ? undefined : t`Leave empty to keep current`
                          }
                          autoComplete="off"
                          showToggleLabel={t`Show password`}
                          hideToggleLabel={t`Hide password`}
                        />
                      </FormControl>
                      <FormMessage />
                    </FormItem>
                  )}
                />
                <FormField
                  control={form.control}
                  name="disable_ssl"
                  defaultValue={true}
                  render={({ field }) => (
                    <FormItem className="flex items-center w-[62.5%]">
                      <FormLabel className="w-1/5 mr-2 mt-2">
                        <Trans>Disable SSL</Trans>
                      </FormLabel>
                      <FormControl>
                        <Switch
                          checked={field.value}
                          onCheckedChange={field.onChange}
                        />
                      </FormControl>
                      <FormMessage />
                    </FormItem>
                  )}
                />
                <FormField
                  control={form.control}
                  name="glob"
                  defaultValue={"['**/*.parquet', '**/*.csv', '**/*.json']"}
                  render={({ field }) => (
                    <FormItem className="flex items-center w-[62.5%]">
                      <FormLabel className="w-1/5 mr-2 mt-2">
                        <Trans>Glob</Trans>
                      </FormLabel>
                      <FormControl className="w-4/5">
                        <Input
                          placeholder="**/*.parquet or ['**/*.parquet', '**/*.csv']"
                          {...field}
                          value={field.value ?? ''}
                        />
                      </FormControl>
                      <FormMessage />
                    </FormItem>
                  )}
                />
              </>
            ) : null}
            {watchDialect == 'duckdb' ||
            watchDialect == 'sqlite' ||
            watchDialect == 'folder' ? (
              <>
                <FormField
                  control={form.control}
                  name="path"
                  render={({ field }) => (
                    <FormItem className="flex items-center w-[62.5%]">
                      <FormLabel className="w-1/5 mr-2 mt-2">
                        <Trans>Path</Trans>
                      </FormLabel>
                      <FormControl className="w-4/5">
                        <ButtonGroup>
                          <Input placeholder={t`Search...`} {...field} />
                          <Button
                            aria-label={t`Select`}
                            variant="outline"
                            onClick={async (e) => {
                              e.preventDefault();
                              const file = await dialog.open({
                                multiple: false,
                                directory: watchDialect == 'folder',
                              });
                              if (file) {
                                form.setValue('path', file);
                              }
                            }}
                          >
                            <Trans>Select</Trans>
                          </Button>
                        </ButtonGroup>
                      </FormControl>
                    </FormItem>
                  )}
                />
              </>
            ) : null}
            {watchDialect == 'duckdb' ? (
              <>
                <FormField
                  control={form.control}
                  name="cwd"
                  render={({ field }) => (
                    <FormItem className="flex items-center w-[62.5%]">
                      <FormLabel className="w-1/5 mr-2 mt-2">
                        <Trans>Work Path</Trans>
                      </FormLabel>
                      <FormControl className="w-4/5">
                        <Input {...field} />
                      </FormControl>
                      <FormMessage />
                    </FormItem>
                  )}
                />
              </>
            ) : null}
            <FormField
              control={form.control}
              name="schemaRefreshMinutes"
              render={({ field }) => (
                <FormItem className="w-[62.5%]">
                  <div className="flex items-center">
                    <FormLabel className="w-1/5 mr-2 mt-2">
                      <Trans>Refresh (min)</Trans>
                    </FormLabel>
                    <FormControl className="w-4/5">
                      <Input
                        type="number"
                        min={0}
                        max={24 * 60}
                        value={field.value ?? 0}
                        onChange={(e) => {
                          const n = Number(e.target.value);
                          field.onChange(
                            Number.isFinite(n)
                              ? resolveSchemaRefreshMinutes(n)
                              : 0,
                          );
                        }}
                      />
                    </FormControl>
                  </div>
                  <FormDescription className="pl-[calc(20%+0.5rem)] text-xs text-muted-foreground">
                    <Trans>
                      Use 0 to keep the current list. A positive number reloads
                      databases, schemas, and tables on that interval.
                    </Trans>
                  </FormDescription>
                  <FormMessage />
                </FormItem>
              )}
            />
          </TabsContent>

          {supportsSsh ? (
            <TabsContent
              value="ssh"
              className="mt-4 min-h-0 flex-1 space-y-4 overflow-y-auto"
            >
              <FormField
                control={form.control}
                name="ssh_tunnel.enabled"
                render={({ field }) => (
                  <FormItem className="flex items-center w-[62.5%]">
                    <FormLabel className="w-1/5 mr-2 mt-2">
                      <Trans>Enable SSH</Trans>
                    </FormLabel>
                    <FormControl>
                      <Switch
                        checked={!!field.value}
                        onCheckedChange={field.onChange}
                      />
                    </FormControl>
                    <FormMessage />
                  </FormItem>
                )}
              />
              {watchSshEnabled ? (
                <>
                  <FormField
                    control={form.control}
                    name="ssh_tunnel.profile_id"
                    render={({ field }) => (
                      <FormItem className="flex items-center w-[62.5%]">
                        <FormLabel className="w-1/5 mr-2 mt-2">
                          <Trans>SSH Profile</Trans>
                        </FormLabel>
                        <Select
                          value={field.value || '__manual__'}
                          onValueChange={(value) => {
                            const id =
                              typeof value === 'string'
                                ? value
                                : value != null &&
                                    typeof value === 'object' &&
                                    'value' in value
                                  ? String((value as { value: unknown }).value)
                                  : '__manual__';
                            if (id === '__manual__') {
                              field.onChange('');
                              form.setValue('ssh_tunnel.profile_id', '', {
                                shouldDirty: true,
                              });
                            } else {
                              field.onChange(id);
                              // Clear one-off secrets; profile vault is used.
                              form.setValue('ssh_tunnel.password', '', {
                                shouldDirty: true,
                              });
                              form.setValue('ssh_tunnel.passphrase', '', {
                                shouldDirty: true,
                              });
                            }
                          }}
                          items={[
                            {
                              label: t`Manual configuration`,
                              value: '__manual__',
                            },
                            ...sshProfiles.map((p) => ({
                              label: p.displayName,
                              value: p.id,
                            })),
                          ]}
                        >
                          <FormControl className="w-4/5">
                            <SelectTrigger>
                              <SelectValue
                                placeholder={t`Select a saved SSH profile`}
                              />
                            </SelectTrigger>
                          </FormControl>
                          <SelectContent>
                            <SelectGroup>
                              <SelectItem
                                value="__manual__"
                                label={t`Manual configuration`}
                              >
                                <Trans>Manual configuration</Trans>
                              </SelectItem>
                              {sshProfiles.map((p) => (
                                <SelectItem
                                  key={p.id}
                                  value={p.id}
                                  label={p.displayName}
                                >
                                  {p.displayName}
                                </SelectItem>
                              ))}
                            </SelectGroup>
                          </SelectContent>
                        </Select>
                        <FormMessage />
                      </FormItem>
                    )}
                  />
                  <FormDescription className="w-[62.5%] pl-[20%] text-xs text-muted-foreground">
                    <Trans>
                      Manage reusable tunnels in Settings → SSH Profiles.
                    </Trans>
                  </FormDescription>

                  {useSshProfile && selectedSshProfile ? (
                    <div className="w-[62.5%] rounded-md border bg-muted/40 px-3 py-2 text-xs">
                      <div className="font-medium">
                        {selectedSshProfile.displayName}
                      </div>
                      <div className="text-muted-foreground">
                        {selectedSshProfile.username}@
                        {selectedSshProfile.host}:
                        {selectedSshProfile.port || '22'}
                      </div>
                    </div>
                  ) : null}

                  {!useSshProfile ? (
                    <>
                  <FormField
                    control={form.control}
                    name="ssh_tunnel.config_host"
                    render={({ field }) => (
                      <FormItem className="flex items-center w-[62.5%]">
                        <FormLabel className="w-1/5 mr-2 mt-2">
                          <Trans>SSH Config</Trans>
                        </FormLabel>
                        <Select
                          value={field.value || '__custom__'}
                          onValueChange={(value) => {
                            const alias =
                              typeof value === 'string'
                                ? value
                                : value != null &&
                                    typeof value === 'object' &&
                                    'value' in value
                                  ? String((value as { value: unknown }).value)
                                  : '';
                            if (!alias) {
                              return;
                            }
                            field.onChange(alias === '__custom__' ? '' : alias);
                            applySshConfigHost(alias);
                          }}
                          items={[
                            { label: t`Manual Input`, value: '__custom__' },
                            ...sshHosts.map((host) => ({
                              label: host.label,
                              value: host.alias,
                            })),
                          ]}
                        >
                          <FormControl className="w-4/5">
                            <SelectTrigger>
                              <SelectValue
                                placeholder={t`Select from ~/.ssh/config`}
                              />
                            </SelectTrigger>
                          </FormControl>
                          <SelectContent>
                            <SelectGroup>
                              <SelectItem
                                value="__custom__"
                                label={t`Manual Input`}
                              >
                                <Trans>Manual Input</Trans>
                              </SelectItem>
                              {sshHosts.map((host) => (
                                <SelectItem
                                  key={host.alias}
                                  value={host.alias}
                                  label={host.label}
                                >
                                  {host.label}
                                </SelectItem>
                              ))}
                            </SelectGroup>
                          </SelectContent>
                        </Select>
                        <FormMessage />
                      </FormItem>
                    )}
                  />
                  <div className="flex">
                    <FormField
                      control={form.control}
                      name="ssh_tunnel.host"
                      render={({ field }) => (
                        <FormItem className="flex items-center w-[62.5%]">
                          <FormLabel className="w-1/5 mr-2 mt-2">
                            <Trans>SSH Host</Trans>
                          </FormLabel>
                          <FormControl className="w-4/5">
                            <Input
                              placeholder="jump.example.com"
                              {...field}
                              value={field.value ?? ''}
                            />
                          </FormControl>
                          <FormMessage />
                        </FormItem>
                      )}
                    />
                    <FormField
                      control={form.control}
                      name="ssh_tunnel.port"
                      render={({ field }) => (
                        <FormItem className="flex items-center w-[37.5%]">
                          <FormLabel className="ml-4">
                            <Trans>SSH Port</Trans>
                          </FormLabel>
                          <FormControl className="w-2/3">
                            <Input
                              placeholder="22"
                              {...field}
                              value={field.value ?? ''}
                            />
                          </FormControl>
                          <FormMessage />
                        </FormItem>
                      )}
                    />
                  </div>
                  <FormField
                    control={form.control}
                    name="ssh_tunnel.username"
                    render={({ field }) => (
                      <FormItem className="flex items-center w-[62.5%]">
                        <FormLabel className="w-1/5 mr-2 mt-2">
                          <Trans>SSH User</Trans>
                        </FormLabel>
                        <FormControl className="w-4/5">
                          <Input {...field} value={field.value ?? ''} />
                        </FormControl>
                        <FormMessage />
                      </FormItem>
                    )}
                  />
                  <FormField
                    control={form.control}
                    name="ssh_tunnel.password"
                    render={({ field }) => (
                      <FormItem className="flex items-center w-[62.5%]">
                        <FormLabel className="w-1/5 mr-2 mt-2">
                          <Trans>SSH Password</Trans>
                        </FormLabel>
                        <FormControl className="w-4/5">
                          <PasswordInput
                            {...field}
                            value={field.value ?? ''}
                            placeholder={
                              isNew ? undefined : t`Leave empty to keep current`
                            }
                            autoComplete="off"
                            showToggleLabel={t`Show password`}
                            hideToggleLabel={t`Hide password`}
                          />
                        </FormControl>
                        <FormMessage />
                      </FormItem>
                    )}
                  />
                  <FormField
                    control={form.control}
                    name="ssh_tunnel.private_key_path"
                    render={({ field }) => (
                      <FormItem className="flex items-center w-[62.5%]">
                        <FormLabel className="w-1/5 mr-2 mt-2">
                          <Trans>Private Key</Trans>
                        </FormLabel>
                        <FormControl className="w-4/5">
                          <ButtonGroup>
                            <Input
                              placeholder="~/.ssh/id_rsa"
                              {...field}
                              value={field.value ?? ''}
                            />
                            <Button
                              aria-label={t`Select private key`}
                              variant="outline"
                              onClick={async (e) => {
                                e.preventDefault();
                                const file = await dialog.open({
                                  multiple: false,
                                  directory: false,
                                });
                                if (file) {
                                  form.setValue(
                                    'ssh_tunnel.private_key_path',
                                    file,
                                    {
                                      shouldDirty: true,
                                      shouldTouch: true,
                                    },
                                  );
                                }
                              }}
                            >
                              <Trans>Select</Trans>
                            </Button>
                          </ButtonGroup>
                        </FormControl>
                        <FormMessage />
                      </FormItem>
                    )}
                  />
                  <FormField
                    control={form.control}
                    name="ssh_tunnel.passphrase"
                    render={({ field }) => (
                      <FormItem className="flex items-center w-[62.5%]">
                        <FormLabel className="w-1/5 mr-2 mt-2">
                          <Trans>Key Passphrase</Trans>
                        </FormLabel>
                        <FormControl className="w-4/5">
                          <PasswordInput
                            {...field}
                            value={field.value ?? ''}
                            placeholder={
                              isNew ? undefined : t`Leave empty to keep current`
                            }
                            autoComplete="off"
                            showToggleLabel={t`Show password`}
                            hideToggleLabel={t`Hide password`}
                          />
                        </FormControl>
                        <FormMessage />
                      </FormItem>
                    )}
                  />
                  <FormField
                    control={form.control}
                    name="ssh_tunnel.host_key_policy"
                    render={({ field }) => (
                      <FormItem className="flex items-center w-[62.5%]">
                        <FormLabel className="w-1/5 mr-2 mt-2">
                          <Trans>Host key</Trans>
                        </FormLabel>
                        <Select
                          value={field.value ?? 'insecure'}
                          onValueChange={(v) =>
                            field.onChange(
                              (typeof v === 'string' ? v : 'insecure') as
                                | 'insecure'
                                | 'accept_new'
                                | 'strict',
                            )
                          }
                          items={[
                            {
                              label: t`Trust all (insecure)`,
                              value: 'insecure',
                            },
                            {
                              label: t`Accept new keys`,
                              value: 'accept_new',
                            },
                            {
                              label: t`Strict (known_hosts)`,
                              value: 'strict',
                            },
                          ]}
                        >
                          <FormControl className="w-4/5">
                            <SelectTrigger>
                              <SelectValue />
                            </SelectTrigger>
                          </FormControl>
                          <SelectContent>
                            <SelectGroup>
                              <SelectItem
                                value="insecure"
                                label={t`Trust all (insecure)`}
                              >
                                <Trans>Trust all (insecure)</Trans>
                              </SelectItem>
                              <SelectItem
                                value="accept_new"
                                label={t`Accept new keys`}
                              >
                                <Trans>Accept new keys</Trans>
                              </SelectItem>
                              <SelectItem
                                value="strict"
                                label={t`Strict (known_hosts)`}
                              >
                                <Trans>Strict (known_hosts)</Trans>
                              </SelectItem>
                            </SelectGroup>
                          </SelectContent>
                        </Select>
                        <FormMessage />
                      </FormItem>
                    )}
                  />
                    </>
                  ) : null}
                </>
              ) : null}
            </TabsContent>
          ) : null}

          <TabsContent
            value="databases"
            className="mt-4 min-h-0 flex-1 space-y-4 overflow-y-auto"
          >
            <div className="space-y-2">
              <div className="flex items-center justify-between">
                <FormLabel>
                  <Trans>Select databases to display</Trans>
                </FormLabel>
                <div className="flex items-center gap-1">
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 px-2 text-xs"
                    onClick={() => form.setValue('visibleDatabases', [...availableDatabases].sort((a, b) => a.localeCompare(b)))}
                  >
                    <Trans>Select All</Trans>
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 px-2 text-xs"
                    onClick={() => form.setValue('visibleDatabases', [])}
                  >
                    <Trans>Deselect All</Trans>
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    className="h-7 px-2 text-xs"
                    onClick={() => {
                      const current = form.getValues('visibleDatabases') ?? [];
                      const inverted = availableDatabases.filter((db) => !current.includes(db));
                      form.setValue('visibleDatabases', inverted);
                    }}
                  >
                    <Trans>Invert</Trans>
                  </Button>
                  {onRefreshDatabases ? (
                    <TooltipButton
                      tooltip={t`Refresh database list`}
                      icon={<RefreshCw />}
                      onClick={onRefreshDatabases}
                    />
                  ) : null}
                </div>
              </div>
              <FormDescription className="text-xs text-muted-foreground">
                <Trans>Only selected databases will be shown in the sidebar</Trans>
              </FormDescription>
              <Input
                placeholder={t`Search databases...`}
                value={dbSearch}
                onChange={(e) => setDbSearch(e.target.value)}
                className="h-8"
              />
              <div className="space-y-2 pt-2">
                {availableDatabases
                  .filter((db) => db.toLowerCase().includes(dbSearch.toLowerCase()))
                  .sort((a, b) => a.localeCompare(b))
                  .map((db) => (
                    <FormField
                      key={db}
                      control={form.control}
                      name="visibleDatabases"
                      render={({ field }) => (
                        <FormItem className="flex flex-row items-center space-x-2 space-y-0">
                          <FormControl>
                            <Checkbox
                              checked={field.value?.includes(db) ?? false}
                              onCheckedChange={(checked) => {
                                const currentValue = field.value ?? [];
                                if (checked) {
                                  field.onChange([...currentValue, db]);
                                } else {
                                  field.onChange(currentValue.filter((v) => v !== db));
                                }
                              }}
                            />
                          </FormControl>
                          <FormLabel className="font-normal cursor-pointer">
                            {db}
                          </FormLabel>
                        </FormItem>
                      )}
                    />
                  ))}
                {availableDatabases.length === 0 ? (
                  <p className="text-sm text-muted-foreground py-4 text-center">
                    <Trans>No databases available. Click refresh to fetch.</Trans>
                  </p>
                ) : null}
              </div>
            </div>
          </TabsContent>
        </Tabs>
      </form>
    </Form>
  );
}

export function DatabaseDialog() {
  const { t } = useLingui();
  const [open, setOpen] = useState(false);
  const [testing, setTesting] = useState(false);
  const [availableDatabases, setAvailableDatabases] = useState<string[]>([]);
  const form = useForm<ConnectionFormValues>({
    defaultValues: {
      disable_ssl: true,
      displayName: '',
      dialect: undefined,
      schemaRefreshMinutes: 0,
    },
  });
  const appendDB = useDBListStore((state) => state.append);
  const updateDB = useDBListStore((state) => state.updateByConfig);

  async function handleSubmit(values: ConnectionFormValues) {
    const id = nanoid();
    const config = toDialectConfig(values);
    const displayName = resolveConnectionDisplayName(values);
    const initData = {
      id,
      dialect: config.dialect,
      config,
      displayName,
      schemaRefreshMinutes: resolveSchemaRefreshMinutes(
        values.schemaRefreshMinutes,
      ),
      data: { name: displayName, path: displayName } as TreeNode,
      loading: true,
    };
    // Await register so registry is ready before tree refresh.
    await appendDB(initData);
    setOpen(false);
    form.reset({
      disable_ssl: true,
      displayName: '',
      dialect: undefined,
      schemaRefreshMinutes: 0,
    });
    await updateDB(id, config);
  }

  async function handleTest() {
    const values = form.getValues();
    if (!values.dialect) {
      toast.error(t`Select a dialect first`);
      return;
    }
    setTesting(true);
    try {
      await runConnectionTest(values);
      // Fetch database list after successful connection (lightweight, no tables/columns)
      const databases = await listDatabases(toDialectConfig(values));
      setAvailableDatabases(databases);
      // If no visibleDatabases set, select all by default
      if (!form.getValues('visibleDatabases') && databases.length > 0) {
        form.setValue('visibleDatabases', databases);
      }
      toast.success(t`Connection successful`);
    } catch (error) {
      console.error(error);
      toast.error(
        error instanceof Error ? error.message : t`Connection failed`,
      );
    } finally {
      setTesting(false);
    }
  }

  async function handleRefreshDatabases() {
    const values = form.getValues();
    if (!values.dialect) {
      return;
    }
    try {
      const databases = await listDatabases(toDialectConfig(values));
      // Merge with existing visibleDatabases to preserve previously selected ones
      const currentVisible = form.getValues('visibleDatabases') ?? [];
      const merged = [...new Set([...databases, ...currentVisible])].sort((a, b) => a.localeCompare(b));
      setAvailableDatabases(merged);
      // If no visibleDatabases set, select all by default
      if (!form.getValues('visibleDatabases') && databases.length > 0) {
        form.setValue('visibleDatabases', databases);
      }
    } catch (error) {
      console.error(error);
      toast.error(
        error instanceof Error ? error.message : t`Failed to refresh databases`,
      );
    }
  }

  return (
    <Dialog
      open={open}
      onOpenChange={setOpen}
      title={<Trans>New Connection</Trans>}
      className="min-w-[800px] min-h-[500px]"
      trigger={<TooltipButton tooltip={t`Add data`} icon={<IconDatabasePlus />} />}
    >
      <DatabaseForm form={form} handleSubmit={handleSubmit} availableDatabases={availableDatabases} onRefreshDatabases={handleRefreshDatabases} />
      <DialogFooter>
        <DialogClose render={<Button variant="secondary"><Trans>Cancel</Trans></Button>}></DialogClose>
        <Button
          type="button"
          variant="outline"
          disabled={testing}
          onClick={() => void handleTest()}
        >
          {testing ? <Trans>Testing…</Trans> : <Trans>Test Connection</Trans>}
        </Button>
        <Button type="submit" onClick={form.handleSubmit(handleSubmit)}>
          <Trans>Ok</Trans>
        </Button>
      </DialogFooter>
    </Dialog>
  );
}
