import type { DBType, DialectConfig, DialectType } from '@/stores/dbList';
import type { TreeNode } from '@/types';

const SCHEMA_DIALECTS = new Set<DialectType>([
  'postgres',
  'cockroachdb',
  'duckdb',
]);

const NO_DATABASE_DIALECTS = new Set<DialectType>(['folder', 'file', 'quack']);

const PREFERRED_SCHEMAS = ['public', 'main'];

export type EditorSessionSelection = {
  database?: string;
  schema?: string;
};

export type EditorSessionNamespace = {
  databases: string[];
  schemas: string[];
  database?: string;
  schema?: string;
  showDatabase: boolean;
  showSchema: boolean;
};

function trimName(value?: string | null): string | undefined {
  const next = value?.trim();
  return next ? next : undefined;
}

function nodeType(node: TreeNode): string {
  return (node.type ?? '').toLowerCase();
}

function configDatabase(config?: DialectConfig): string | undefined {
  if (!config || typeof config !== 'object' || !('database' in config)) {
    return undefined;
  }
  return trimName(
    typeof config.database === 'string' ? config.database : undefined,
  );
}

function uniqueSorted(names: string[]): string[] {
  return [...new Set(names.filter((name) => name.trim().length > 0))].sort(
    (a, b) => a.localeCompare(b),
  );
}

function databaseNodes(connection: DBType): TreeNode[] {
  const children = connection.data?.children ?? [];
  const typed = children.filter((child) => nodeType(child) === 'database');
  const nodes = typed.length > 0 ? typed : children;
  const visible = connection.visibleDatabases;
  if (visible && visible.length > 0) {
    return nodes.filter((node) => visible.includes(node.name));
  }
  return nodes;
}

export function dialectShowsDatabase(
  dialect?: DialectType | string | null,
): boolean {
  return !!dialect && !NO_DATABASE_DIALECTS.has(dialect as DialectType);
}

export function dialectShowsSchema(
  dialect?: DialectType | string | null,
): boolean {
  return !!dialect && SCHEMA_DIALECTS.has(dialect as DialectType);
}

export function listEditorDatabases(connection?: DBType): string[] {
  if (!connection || !dialectShowsDatabase(connection.dialect)) {
    return [];
  }
  const fromTree = databaseNodes(connection).map((node) => node.name);
  if (fromTree.length > 0) {
    return uniqueSorted(fromTree);
  }
  const fromMeta = Object.keys(connection.meta ?? {});
  if (fromMeta.length > 0) {
    const visible = connection.visibleDatabases;
    const names =
      visible && visible.length > 0
        ? fromMeta.filter((name) => visible.includes(name))
        : fromMeta;
    return uniqueSorted(names);
  }
  const fallback =
    configDatabase(connection.config) ?? trimName(connection.defaultDatabase);
  return fallback ? [fallback] : [];
}

export function listEditorSchemas(
  connection: DBType | undefined,
  database?: string,
): string[] {
  if (!connection || !dialectShowsSchema(connection.dialect)) {
    return [];
  }
  const dbName = trimName(database);
  if (connection.dialect === 'postgres' || connection.dialect === 'cockroachdb') {
    const node = databaseNodes(connection).find(
      (child) => child.name === dbName || child.path === dbName,
    );
    const schemas = (node?.children ?? [])
      .filter((child) => nodeType(child) === 'schema')
      .map((child) => child.name);
    if (schemas.length > 0) {
      return uniqueSorted(schemas);
    }
  }
  if (dbName && connection.tableSchemas?.[dbName]) {
    return uniqueSorted(Object.keys(connection.tableSchemas[dbName]));
  }
  if (connection.dialect === 'duckdb' && connection.tableSchemas) {
    const names = new Set<string>();
    for (const schemas of Object.values(connection.tableSchemas)) {
      for (const schema of Object.keys(schemas)) {
        names.add(schema);
      }
    }
    if (names.size > 0) {
      return uniqueSorted([...names]);
    }
  }
  return [];
}

export function defaultEditorSchema(schemas: string[]): string | undefined {
  for (const preferred of PREFERRED_SCHEMAS) {
    if (schemas.includes(preferred)) {
      return preferred;
    }
  }
  return schemas[0];
}

function pickListed(
  value: string | undefined,
  list: string[],
): string | undefined {
  if (value && (list.length === 0 || list.includes(value))) {
    return value;
  }
  return undefined;
}

export function resolveEditorSession(
  tab: { database?: string; schema?: string } | undefined,
  connection?: DBType,
): EditorSessionNamespace {
  const databases = listEditorDatabases(connection);
  const database =
    pickListed(trimName(tab?.database), databases) ??
    pickListed(configDatabase(connection?.config), databases) ??
    (connection &&
    connection.dialect !== 'postgres' &&
    connection.dialect !== 'cockroachdb'
      ? pickListed(trimName(connection.defaultDatabase), databases)
      : undefined) ??
    databases[0];
  const schemas = listEditorSchemas(connection, database);
  const tabSchema = trimName(tab?.schema);
  const schema =
    pickListed(tabSchema, schemas) ??
    defaultEditorSchema(schemas) ??
    tabSchema;
  const showDatabase =
    dialectShowsDatabase(connection?.dialect) && databases.length > 0;
  const showSchema =
    dialectShowsSchema(connection?.dialect) &&
    (schemas.length > 0 || !!schema);
  return {
    databases,
    schemas,
    database: showDatabase ? database : undefined,
    schema: showSchema ? schema : undefined,
    showDatabase,
    showSchema,
  };
}

export function sessionAfterDatabaseChange(
  connection: DBType | undefined,
  database: string,
): EditorSessionSelection {
  const schemas = listEditorSchemas(connection, database);
  return {
    database,
    schema: dialectShowsSchema(connection?.dialect)
      ? defaultEditorSchema(schemas)
      : undefined,
  };
}

export function sessionFromTablePath(
  dialect: DialectType | string | undefined,
  tablePath?: string,
): EditorSessionSelection {
  const path = trimName(tablePath);
  if (!path || path.includes('/') || path.includes('\\')) {
    return {};
  }
  const parts = path.split('.').filter((part) => part.length > 0);
  if (dialect === 'postgres' || dialect === 'cockroachdb') {
    if (parts.length >= 3) {
      return { database: parts[0], schema: parts[parts.length - 2] };
    }
    if (parts.length === 2) {
      return { schema: parts[0] };
    }
    return {};
  }
  if (dialect === 'duckdb') {
    if (parts.length >= 3) {
      return { database: parts[0], schema: parts[1] };
    }
    if (parts.length === 2) {
      return { schema: parts[0] };
    }
    return {};
  }
  if (parts.length >= 2) {
    return { database: parts[0] };
  }
  return {};
}

export function completionDefaultNamespace(
  dialect: DialectType | string | undefined,
  session: EditorSessionSelection,
  fallback?: string,
): string | undefined {
  if (dialect === 'postgres' || dialect === 'cockroachdb') {
    return session.schema ?? fallback;
  }
  return session.database ?? fallback;
}

export function querySchemaForDialect(
  dialect: DialectType | string | undefined,
  schema?: string,
): string | undefined {
  if (!dialectShowsSchema(dialect)) {
    return undefined;
  }
  return trimName(schema);
}
