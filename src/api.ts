import { Data, Table, Utf8, tableFromIPC } from '@apache-arrow/ts';
import { invoke } from '@tauri-apps/api/core';
import { Update } from '@tauri-apps/plugin-updater';
import { uniqBy } from 'es-toolkit';
import { nanoid } from 'nanoid';

import {
  flattenSshTunnelForBackend,
  pickSecrets,
  resolveConnectionSecretsForRegister,
  stripSecrets,
} from '@/lib/connectionConfig';
import type { DialectRef } from '@/lib/connectionRef';
import { registerConnectionBackend } from '@/lib/connectionRef';
import { ArrowResponse, SchemaType } from '@/stores/dataset';
import { DBType, DialectConfig } from '@/stores/dbList';
import { UpdaterSource } from '@/stores/setting';

import { TreeNode } from './types';

export type TitleType = {
  name: string;
  type: string;
};

export type SqlParseLocation = {
  line: number;
  column: number;
  message?: string;
};

export type ResultType<T = unknown> = {
  total: number;
  data: T[];
  tableSchema: SchemaType[];
  code: number;
  elapsed?: number;
  sql?: string;
  message: string;
  /** sqlparser location relative to executed SQL (when parse fails on error). */
  parseLocation?: SqlParseLocation;
};

function bigIntReplacer(_key: string, value: any) {
  if (typeof value === 'bigint') {
    return value.toString();
  }
  return value;
}

export function arrowToJSON(value: Data, space = 2) {
  try {
    return JSON.stringify(value, bigIntReplacer, space);
  } catch {
    return value.toString();
  }
}

export function convertArrow(arrowData: Array<number>, titles?: TitleType[]) {
  const table: Table = tableFromIPC(Uint8Array.from(arrowData));
  const tableSchema: SchemaType[] = table.schema.fields.map((field, i) => {
    return {
      name: field.name,
      dataType: field.type,
      nullable: field.nullable,
      metadata: field.metadata,
      type: titles?.[i]?.type ?? field.type,
    };
  });

  const data = table.toArray().map((item) => item.toJSON());

  console.table(data.slice(0, 10));
  console.table(tableSchema);
  return {
    data,
    tableSchema,
  };
}

/** Convert backend rows payload into the same shape as convertArrow. */
export function convertRows(
  rows: Record<string, unknown>[] | undefined,
  columns?: TitleType[],
  titles?: TitleType[],
): { data: Record<string, unknown>[]; tableSchema: SchemaType[] } {
  const cols = columns?.length ? columns : titles ?? [];
  const data = rows ?? [];
  // Infer column names from first row if titles missing.
  const names =
    cols.length > 0
      ? cols.map((c) => c.name)
      : data[0]
        ? Object.keys(data[0])
        : [];
  const typeByName = new Map(cols.map((c) => [c.name, c.type]));
  const utf8 = new Utf8();
  const tableSchema: SchemaType[] = names.map((name) => ({
    name,
    dataType: utf8,
    nullable: true,
    metadata: undefined,
    type: typeByName.get(name) ?? 'utf8',
  }));
  return { data, tableSchema };
}

function convert(res: ArrowResponse): ResultType {
  const {
    data,
    titles,
    sql,
    total,
    code,
    message,
    elapsed,
    format,
    columns,
    rows,
    parseLocation,
  } = res;

  // Prefer explicit rows format, or rows payload when IPC bytes are absent.
  const useRows =
    format === 'rows' || (rows != null && (!data || data.length === 0));

  if (useRows) {
    if (code !== 0 && (!rows || rows.length === 0)) {
      return {
        data: [],
        tableSchema: [],
        total: 0,
        code,
        message,
        sql,
        elapsed,
        parseLocation,
      };
    }
    const converted = convertRows(rows, columns, titles);
    return {
      ...converted,
      total: total ?? converted.data.length,
      code: code === 0 ? 0 : code,
      sql,
      elapsed,
      message,
      parseLocation,
    };
  }

  if (code === 0) {
    if (!data?.length) {
      return {
        data: [],
        tableSchema: (titles ?? []).map((t) => ({
          name: t.name,
          dataType: new Utf8(),
          nullable: true,
          metadata: undefined,
          type: t.type,
        })),
        total: total ?? 0,
        code,
        sql,
        elapsed,
        message,
        parseLocation,
      };
    }
    return {
      ...convertArrow(data, titles),
      total: total ?? data.length,
      code,
      sql,
      elapsed,
      message,
      parseLocation,
    };
  }

  // Keep sql on failure so the toolbar SQL viewer can show the failed statement.
  return {
    data: [],
    tableSchema: [],
    total: 0,
    code,
    message,
    sql,
    elapsed,
    parseLocation,
  };
}

export type QueryParams = {
  sql: string;
  limit: number;
  offset: number;
  dialect?: DialectRef;
  /** Active schema for dialects that support SET search_path / SET schema. */
  schema?: string;
  /** When set, backend registers an inflight token; call `cancelQuery` with the same id. */
  requestId?: string;
};

export type QueryTableParams = {
  table: string;
  limit: number;
  offset: number;
  where?: string;
  orderBy?: string;
  /** Appended after `*` in `SELECT *… FROM table`, e.g. `, a+1 AS a1`. */
  selectExtras?: string;
  dialect?: DialectRef;
  /** When set, backend registers an inflight token; call `cancelQuery` with the same id. */
  requestId?: string;
};

export async function query(params: QueryParams): Promise<ResultType> {
  console.debug('query sql params:', params);
  const res = await invoke<ArrowResponse>('query', params);
  return convert(res);
}

export async function pagingQuery(params: QueryParams): Promise<ResultType> {
  console.debug('query sql params:', params);
  const res = await invoke<ArrowResponse>('paging_query', params);
  return convert(res);
}

/** Cancel an in-flight query previously started with `requestId`. */
export async function cancelQuery(requestId: string): Promise<boolean> {
  return invoke<boolean>('cancel_query', { requestId });
}

export type AnalyzeSqlTemplateResult = {
  hasTemplate: boolean;
  placeholders: string[];
  provided: Record<string, string[]>;
  missing: string[];
  templateBody: string;
};

export type ExpandedStatement = {
  sql: string;
  binding: Record<string, string>;
};

export type ExpandSqlTemplateResult = {
  statements: ExpandedStatement[];
};

/** Parse leading block-comment @vars YAML and Jinja {{ name }} placeholders. */
export async function analyzeSqlTemplate(
  sql: string,
): Promise<AnalyzeSqlTemplateResult> {
  return invoke<AnalyzeSqlTemplateResult>('analyze_sql_template', { sql });
}

/** Expand SQL template with comment vars + optional overrides (cartesian product). */
export async function expandSqlTemplate(
  sql: string,
  overrides?: Record<string, string[]>,
): Promise<ExpandSqlTemplateResult> {
  return invoke<ExpandSqlTemplateResult>('expand_sql_template', {
    sql,
    overrides: overrides ?? null,
  });
}

export type CapabilitiesResponse = {
  dialect: string;
  capabilities: string[];
};

/** Capability flags for UI gating (export / find / drop_table / …). */
export async function connectionCapabilities(
  dialect: DialectRef | { dialect: string },
): Promise<CapabilitiesResponse> {
  return invoke<CapabilitiesResponse>('connection_capabilities', { dialect });
}

/** Update backend session idle TTL (`0` disables eviction). Returns applied seconds. */
export async function setSessionIdleTtl(secs: number): Promise<number> {
  return invoke<number>('set_session_idle_ttl', { secs });
}

export async function getSessionIdleTtl(): Promise<number> {
  return invoke<number>('get_session_idle_ttl');
}

export type ProcessMemorySnapshot = {
  ducklingWsMb?: number | null;
  ducklingPrivateMb?: number | null;
  webviewWsMb?: number | null;
  webviewPrivateMb?: number | null;
  webviewCount: number;
  totalWsMb?: number | null;
  totalPrivateMb?: number | null;
  dbSessions: number;
  pid: number;
};

export type MemoryLogLine = ProcessMemorySnapshot & {
  ts: string;
  mainTabs: number;
  softClosedEditors: number;
  resultTabs: number;
  resultRows: number;
  resultEstKb: number;
  openTableTabs: number;
  notes?: string | null;
};

export async function getMemorySnapshot(): Promise<ProcessMemorySnapshot> {
  return invoke<ProcessMemorySnapshot>('get_memory_snapshot');
}

export async function appendMemoryLog(metrics: {
  mainTabs: number;
  softClosedEditors: number;
  resultTabs: number;
  resultRows: number;
  resultEstKb: number;
  openTableTabs: number;
  notes?: string;
}): Promise<MemoryLogLine> {
  return invoke<MemoryLogLine>('append_memory_log', {
    mainTabs: metrics.mainTabs,
    softClosedEditors: metrics.softClosedEditors,
    resultTabs: metrics.resultTabs,
    resultRows: metrics.resultRows,
    resultEstKb: metrics.resultEstKb,
    openTableTabs: metrics.openTableTabs,
    notes: metrics.notes ?? null,
  });
}

export async function readMemoryLogTail(
  limit?: number,
): Promise<MemoryLogLine[]> {
  return invoke<MemoryLogLine[]>('read_memory_log_tail', { limit });
}

export async function clearMemoryLog(): Promise<void> {
  await invoke('clear_memory_log');
}

export async function openDiagnosticsDir(): Promise<string> {
  return invoke<string>('open_diagnostics_dir');
}

export async function queryTable(
  params: QueryTableParams,
): Promise<ResultType> {
  console.debug('query table params:', params);
  const res = await invoke<ArrowResponse>('query_table', params);
  return convert(res);
}

export type ExportFormat = 'csv' | 'tsv' | 'json' | 'parquet' | 'xlsx';

export type ExportOptions = {
  header?: boolean;
  delimiter?: string;
  quote?: string;
  compression?: string;
  compression_level?: number;
  json_array?: boolean;
};

export async function exportCsv(
  params: QueryParams & {
    file: string;
    format?: ExportFormat;
    options?: ExportOptions;
    dbId?: string;
    requestId?: string;
  },
): Promise<void> {
  console.debug('params:', params);
  const dialect =
    params.dialect ??
    (params.dbId ? { connectionId: params.dbId } : undefined);
  await invoke('export', {
    ...params,
    dialect,
  });
}

export type MetadataType = {
  database: string;
  /** Schema inside `database`. Absent for dialects that key `database` by schema or catalog only. */
  schema?: string | null;
  table: string;
  columns: [string, string][];
};

export type ColumnInfo = { name: string; type: string };
export type TableSchemaMap = Record<string, Record<string, Record<string, ColumnInfo[]>>>;

const PREFERRED_SCHEMAS = new Set(['main', 'public']);

function schemaWins(schema: string | null | undefined, database: string): boolean {
  if (!schema) return true;
  return schema === database || PREFERRED_SCHEMAS.has(schema);
}

export type FunctionMetaDto = {
  name: string;
  kind?: string | null;
};

export function convertMeta(data: MetadataType[]): {
  tables: Record<string, Record<string, ColumnInfo[]>>;
  tableSchemas: TableSchemaMap;
} {
  const tables: Record<string, Record<string, ColumnInfo[]>> = {};
  const tableSchemas: TableSchemaMap = {};
  const flatSchema: Record<string, string> = {};
  for (const { database, schema, table, columns } of data) {
    const cols = columns.map(([name, type]) => ({ name, type }));
    if (schema) {
      tableSchemas[database] ??= {};
      tableSchemas[database][schema] ??= {};
      tableSchemas[database][schema][table] = cols;
    }
    const previous = flatSchema[`${database}\0${table}`];
    const replace = !previous || schemaWins(schema, database);
    if (replace) {
      tables[database] ??= {};
      tables[database][table] = cols;
      if (schema) flatSchema[`${database}\0${table}`] = schema;
    }
  }
  return { tables, tableSchemas };
}

/**
 * Lightweight connectivity check (does not load full schema for SQL dialects).
 * - With `connectionId`: re-register form profile so vault can fill empty secrets, then test by id.
 * - Without id: send ad-hoc flattened config (must include credentials from the form).
 */
export async function testConnection(
  config: DialectConfig,
  options?: { connectionId?: string },
): Promise<void> {
  if (options?.connectionId) {
    await registerConnectionBackend(
      options.connectionId,
      config,
      pickSecrets(config),
    );
    await invoke('test_connection', {
      dialect: { connectionId: options.connectionId },
    });
    return;
  }
  // Ad-hoc test: resolve SSH profile + secrets into flat DialectPayload.
  const secrets = await resolveConnectionSecretsForRegister(
    config,
    pickSecrets(config),
  );
  const dialect = {
    ...flattenSshTunnelForBackend(config),
    password: secrets.password,
    token: secrets.token,
    ssh_password: secrets.ssh_password,
    ssh_passphrase: secrets.ssh_passphrase,
  };
  await invoke('test_connection', { dialect });
}

/**
 * Open / refresh a connection.
 * - With `connectionId`: backend loads credentials from registry (password not needed from UI).
 * - Without id: ad-hoc payload (first open); caller should register afterward.
 */
export async function getDB(
  dialect: DialectConfig | DialectRef,
  connectionId?: string,
): Promise<DBType> {
  const id =
    connectionId ??
    ('connectionId' in dialect && dialect.connectionId
      ? dialect.connectionId
      : nanoid());

  // Ensure backend registry has this connection before querying by id-only.
  if (!('connectionId' in dialect && dialect.connectionId) && !connectionId) {
    // First-time open: send full config once, then register for subsequent calls.
    const full = dialect as DialectConfig;
    // Backend DialectPayload expects flat `ssh_*` fields.
    const backendDialect = flattenSshTunnelForBackend(full);
    const [tree, colMeta, functions] = await Promise.all([
      invoke<TreeNode>('get_db', { dialect: backendDialect }),
      invoke<MetadataType[]>('all_columns', { dialect: backendDialect }),
      listFunctionsSafe(backendDialect),
    ]);
    await registerConnectionBackend(id, full);

    let defaultDatabase = '';
    if (uniqBy(colMeta, (item) => item.database).length == 1) {
      defaultDatabase = colMeta[0].database;
    }
    const { tables: meta, tableSchemas } = convertMeta(colMeta);
    return {
      id,
      dialect: full.dialect,
      data: tree,
      // Never return plaintext secrets to frontend state.
      config: stripSecrets(full),
      meta,
      tableSchemas,
      functions,
      displayName: tree.name,
      defaultDatabase,
    };
  }

  const ref: DialectRef = { connectionId: id };
  const [tree, colMeta, functions] = await Promise.all([
    invoke<TreeNode>('get_db', { dialect: ref }),
    invoke<MetadataType[]>('all_columns', { dialect: ref }),
    listFunctionsSafe(ref),
  ]);

  let defaultDatabase = '';
  if (uniqBy(colMeta, (item) => item.database).length == 1) {
    defaultDatabase = colMeta[0].database;
  }
  const { tables: meta, tableSchemas } = convertMeta(colMeta);
  const dialectName =
    'dialect' in dialect && dialect.dialect
      ? (dialect.dialect as DBType['dialect'])
      : 'duckdb';
  return {
    id,
    dialect: dialectName,
    data: tree,
    config:
      'dialect' in dialect
        ? stripSecrets(dialect as DialectConfig)
        : undefined,
    meta,
    tableSchemas,
    functions,
    displayName: tree.name,
    defaultDatabase,
  };
}

/** Fetch functions for editor completion; fail soft → curated fallback. */
async function listFunctionsSafe(
  dialect: DialectConfig | DialectRef | Record<string, unknown>,
): Promise<FunctionMetaDto[]> {
  try {
    return await invoke<FunctionMetaDto[]>('list_functions', { dialect });
  } catch (e) {
    console.warn('list_functions failed:', e);
    return [];
  }
}

/**
 * Lightweight: list database/schema names only (no tables or columns).
 */
export async function listDatabases(
  dialect: DialectConfig | DialectRef,
  connectionId?: string,
): Promise<string[]> {
  const id =
    connectionId ??
    ('connectionId' in dialect && dialect.connectionId
      ? dialect.connectionId
      : nanoid());

  if (!('connectionId' in dialect && dialect.connectionId) && !connectionId) {
    const full = dialect as DialectConfig;
    const backendDialect = flattenSshTunnelForBackend(full);
    return invoke('list_databases', { dialect: backendDialect });
  }

  const ref: DialectRef = { connectionId: id };
  return invoke('list_databases', { dialect: ref });
}

export async function showSchema(
  schema: string,
  dialect: DialectRef,
): Promise<ResultType> {
  const res = await invoke('show_schema', { schema, dialect });
  return convert(res as ArrowResponse);
}

/** Files below a directory (folder / quack connections). */
export async function listFiles(
  path: string,
  dialect: DialectRef,
): Promise<ResultType> {
  const res = await invoke('list_files', { path, dialect });
  return convert(res as ArrowResponse);
}

export async function showColumns(
  table: string,
  dialect: DialectRef,
): Promise<ResultType> {
  const res = await invoke('show_column', { table, dialect });
  return convert(res as ArrowResponse);
}

export async function dropTable(
  table: string,
  dialect: DialectRef,
): Promise<ResultType> {
  const res = await invoke('drop_table', { table, dialect });
  return convert(res as ArrowResponse);
}

export async function formatSQL(sql: string): Promise<string> {
  const res = await invoke<string>('format_sql', { sql });
  return res;
}

export type SqlfmtCheckResult = {
  available: boolean;
  path: string;
  version: string | null;
  error: string | null;
};

export async function checkSqlfmt(
  path?: string | null,
): Promise<SqlfmtCheckResult> {
  return invoke<SqlfmtCheckResult>('check_sqlfmt', {
    path: path?.trim() ? path.trim() : null,
  });
}

export async function formatSqlWithSqlfmt(
  sql: string,
  options?: {
    path?: string | null;
    lineLength?: number | null;
    dialect?: string | null;
  } | null,
): Promise<string> {
  return invoke<string>('format_sql_sqlfmt', {
    sql,
    path: options?.path?.trim() ? options.path.trim() : null,
    line_length: options?.lineLength ?? null,
    dialect:
      options?.dialect && options.dialect !== 'polyglot'
        ? options.dialect
        : null,
  });
}

export async function find(
  value: string,
  path: string,
  dialect: DialectRef,
): Promise<ResultType> {
  const res = await invoke('find', { value, path, dialect });
  return convert(res as ArrowResponse);
}

export async function openPath(path: string): Promise<string> {
  const res = await invoke<string>('open_path', { path });
  return res;
}

/** Open the app data folder that contains local config (e.g. settings.json). */
export async function openSettingsDir(): Promise<string> {
  return invoke<string>('open_settings_dir');
}

export type CliPathStatus = {
  exePath: string;
  command: string;
  available: boolean;
  managed: boolean;
  systemManaged: boolean;
  resolvedPath: string | null;
  shimPath: string | null;
  pathEntry: string | null;
  pathHint: string | null;
  conflictPath: string | null;
  mcpCommand: string;
};

export async function getCliPathStatus(): Promise<CliPathStatus> {
  return invoke<CliPathStatus>('cli_path_status');
}

export async function installCliPath(): Promise<CliPathStatus> {
  return invoke<CliPathStatus>('cli_path_install');
}

export async function uninstallCliPath(): Promise<CliPathStatus> {
  return invoke<CliPathStatus>('cli_path_uninstall');
}

export type SshConfigHost = {
  alias: string;
  host: string;
  port: number;
  username?: string;
  identity_file?: string;
  label: string;
};

export async function listSshConfigHosts(): Promise<SshConfigHost[]> {
  return invoke<SshConfigHost[]>('list_ssh_config_hosts');
}

export async function listSqlDir(path: string): Promise<TreeNode> {
  return invoke<TreeNode>('list_sql_dir', { path });
}

export async function searchSqlContents(
  paths: string[],
  query: string,
): Promise<string[]> {
  return invoke<string[]>('search_sql_contents', { paths, query });
}

export async function readTextFile(path: string): Promise<string> {
  return invoke<string>('read_text_file', { path });
}

export async function writeTextFile(
  path: string,
  contents: string,
): Promise<void> {
  await invoke('write_text_file', { path, contents });
}

export type ScratchSqlEntry = {
  id: string;
  path: string;
};

export async function getScratchDir(): Promise<string> {
  return invoke<string>('get_scratch_dir');
}

export async function writeScratchSql(
  id: string,
  contents: string,
): Promise<string> {
  return invoke<string>('write_scratch_sql', { id, contents });
}

export async function readScratchSql(id: string): Promise<string> {
  return invoke<string>('read_scratch_sql', { id });
}

export async function deleteScratchSql(id: string): Promise<void> {
  await invoke('delete_scratch_sql', { id });
}

export async function listScratchSql(): Promise<ScratchSqlEntry[]> {
  return invoke<ScratchSqlEntry[]>('list_scratch_sql');
}

export type ConnectionSecretsDto = {
  password?: string;
  ssh_password?: string;
  ssh_passphrase?: string;
  token?: string;
};

export type ConnectionProfileDto = {
  id: string;
  displayName: string;
  dialect: string;
  config?: unknown;
  createdAt?: number;
  updatedAt?: number;
};

export type ConnectionsExportDto = {
  format: string;
  version: number;
  exportedAt: string;
  includeSecrets: boolean;
  connections: ConnectionProfileDto[];
  kdf?: string;
  crypto?: string;
  salt?: string;
  nonce?: string;
  secretsBlob?: string;
};

export async function connectionsExportEncrypt(
  connections: ConnectionProfileDto[],
  secretsById: Record<string, ConnectionSecretsDto>,
  password: string,
): Promise<ConnectionsExportDto> {
  return invoke<ConnectionsExportDto>('connections_export_encrypt', {
    connections,
    secretsById,
    password,
  });
}

export async function connectionsImportDecrypt(
  file: ConnectionsExportDto,
  password: string,
): Promise<Record<string, ConnectionSecretsDto>> {
  return invoke<Record<string, ConnectionSecretsDto>>(
    'connections_import_decrypt',
    { file, password },
  );
}

/** Unique font family names installed on the system. */
export async function listSystemFonts(): Promise<string[]> {
  return invoke<string[]>('list_system_fonts');
}

type AppUpdateMetadata = {
  rid: number;
  currentVersion: string;
  version: string;
  date?: string;
  body?: string;
  rawJson: Record<string, unknown>;
};

export async function checkAppUpdate(options?: {
  source?: UpdaterSource | null;
  proxy?: string | null;
}): Promise<Update | null> {
  const metadata = await invoke<AppUpdateMetadata | null>('check_app_update', {
    source: options?.source ?? 'official',
    proxy: options?.proxy?.trim() ? options.proxy.trim() : null,
  });
  return metadata ? new Update(metadata) : null;
}

export class Connection {
  db: unknown;

  constructor(db: unknown) {
    this.db = db;
  }

  getTables() {}

  showColumns() {}

  dropTable() {}

  execute() {}

  query() {}
}
