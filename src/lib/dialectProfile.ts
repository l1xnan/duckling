import type { MessageDescriptor } from '@lingui/core';
import { msg } from '@lingui/core/macro';

type CapabilityName =
  | 'query'
  | 'metadata'
  | 'paging'
  | 'export'
  | 'find'
  | 'drop_table'
  | 'execute'
  | 'table_browse';

export type IconKind =
  | 'duckdb'
  | 'quack'
  | 'sqlite'
  | 'folder'
  | 'mysql'
  | 'postgres'
  | 'clickhouse'
  | 'server';

export type IdentStyle = 'backtick' | 'double' | 'bracket';
export type SampleStyle =
  | 'tablesample'
  | 'duckdb'
  | 'clickhouse'
  | 'rand'
  | 'top'
  | 'random'
  | 'limit';
export type ExplainStyle = 'mysql' | 'postgres' | 'plain' | 'passthrough';
export type CastStyle = 'text' | 'nvarchar' | 'char';
export type SchemaListStyle = 'mysql' | 'clickhouse' | 'none';
export type FormatterId =
  | 'mysql'
  | 'postgresql'
  | 'tsql'
  | 'sqlite'
  | 'clickhouse'
  | 'duckdb'
  | 'sql';
export type SqlriverId = 'mysql' | 'postgres' | 'duckdb' | 'ansi';
export type BrowsePath = 'folder' | 'quack' | 'none';
export type DescribeStyle =
  | 'mysql'
  | 'postgres'
  | 'sqlite'
  | 'duckdb'
  | 'clickhouse'
  | 'empty';

/**
 * Static description of a dialect. Looked up by the id stored on the
 * connection record, so the UI can render and build SQL with no live session.
 */
export type DialectProfile = {
  id: string;
  label: string | MessageDescriptor;
  defaultPort: string;
  server: boolean;
  icon: IconKind;
  ident: IdentStyle;
  dropDatabaseSegment: boolean;
  sessionDatabaseFromPath: boolean;
  like: 'like' | 'ilike';
  cast: CastStyle;
  booleanLiteral: 'bit' | 'bool';
  formatter: FormatterId;
  sqlriver: SqlriverId;
  functionFamily: string;
  keywordFamily: string;
  caps: readonly CapabilityName[];
  ssl: boolean;
  defaultDisableSsl: boolean;
  sample: SampleStyle;
  explain: ExplainStyle;
  describe: DescribeStyle;
  schemaList: SchemaListStyle;
  browsePath: BrowsePath;
  fileActions: boolean;
  picker: boolean;
  pickerOrder: number;
};

const SQL_CORE: readonly CapabilityName[] = [
  'query',
  'metadata',
  'paging',
  'export',
  'table_browse',
];

const QUERY_ONLY: readonly CapabilityName[] = ['query'];

const FILE_CAPS: readonly CapabilityName[] = ['query', 'paging', 'table_browse'];

const FOLDER_CAPS: readonly CapabilityName[] = [
  ...SQL_CORE,
  'find',
  'drop_table',
];

type ProfileInit = Partial<DialectProfile> &
  Pick<DialectProfile, 'label' | 'pickerOrder'>;

function define(id: string, init: ProfileInit): DialectProfile {
  return {
    id,
    defaultPort: '',
    server: false,
    icon: 'server',
    ident: 'double',
    dropDatabaseSegment: false,
    sessionDatabaseFromPath: false,
    like: 'ilike',
    cast: 'char',
    booleanLiteral: 'bool',
    formatter: 'sql',
    sqlriver: 'ansi',
    functionFamily: id,
    keywordFamily: id,
    caps: SQL_CORE,
    ssl: false,
    defaultDisableSsl: false,
    sample: 'limit',
    explain: 'plain',
    describe: 'empty',
    schemaList: 'none',
    browsePath: 'none',
    fileActions: false,
    picker: true,
    ...init,
  };
}

const mysqlFamily = {
  icon: 'mysql' as const,
  ident: 'backtick' as const,
  like: 'like' as const,
  booleanLiteral: 'bit' as const,
  formatter: 'mysql' as const,
  sqlriver: 'mysql' as const,
  functionFamily: 'mysql',
  sample: 'rand' as const,
  explain: 'mysql' as const,
  describe: 'mysql' as const,
  schemaList: 'mysql' as const,
  server: true,
  defaultPort: '3306',
};

const postgresFamily = {
  icon: 'postgres' as const,
  ident: 'double' as const,
  dropDatabaseSegment: true,
  sessionDatabaseFromPath: true,
  like: 'ilike' as const,
  cast: 'text' as const,
  formatter: 'postgresql' as const,
  sqlriver: 'postgres' as const,
  functionFamily: 'postgres',
  sample: 'tablesample' as const,
  explain: 'postgres' as const,
  describe: 'postgres' as const,
  ssl: true,
  server: true,
  defaultPort: '5432',
};

const duckdbEngine = {
  icon: 'duckdb' as const,
  ident: 'double' as const,
  like: 'ilike' as const,
  cast: 'text' as const,
  formatter: 'duckdb' as const,
  sqlriver: 'duckdb' as const,
  functionFamily: 'duckdb',
  keywordFamily: 'duckdb',
  sample: 'duckdb' as const,
  explain: 'postgres' as const,
  describe: 'empty' as const,
};

export const DIALECT_PROFILES: readonly DialectProfile[] = [
  define('duckdb', {
    label: 'DuckDB',
    pickerOrder: 0,
    ...duckdbEngine,
    describe: 'duckdb',
    caps: [...SQL_CORE, 'drop_table'],
  }),
  define('quack', {
    label: 'DuckDB(Quack)',
    pickerOrder: 1,
    ...duckdbEngine,
    icon: 'quack',
    cast: 'char',
    browsePath: 'quack',
    defaultDisableSsl: true,
  }),
  define('folder', {
    label: msg`Data Folder`,
    pickerOrder: 2,
    ...duckdbEngine,
    icon: 'folder',
    cast: 'char',
    caps: FOLDER_CAPS,
    browsePath: 'folder',
    fileActions: true,
  }),
  define('sqlite', {
    label: 'SQLite',
    pickerOrder: 3,
    icon: 'sqlite',
    like: 'like',
    booleanLiteral: 'bit',
    formatter: 'sqlite',
    sample: 'random',
    describe: 'sqlite',
  }),
  define('mysql', {
    label: 'MySQL',
    pickerOrder: 4,
    ...mysqlFamily,
  }),
  define('mariadb', {
    label: msg`MariaDB`,
    pickerOrder: 5,
    ...mysqlFamily,
  }),
  define('tidb', {
    label: msg`TiDB`,
    pickerOrder: 6,
    ...mysqlFamily,
    defaultPort: '4000',
  }),
  define('cockroachdb', {
    label: msg`CockroachDB`,
    pickerOrder: 7,
    ...postgresFamily,
    defaultPort: '26257',
  }),
  define('mssql', {
    label: msg`SQL Server`,
    pickerOrder: 8,
    ident: 'bracket',
    like: 'like',
    cast: 'nvarchar',
    booleanLiteral: 'bit',
    formatter: 'tsql',
    sample: 'top',
    explain: 'passthrough',
    server: true,
    defaultPort: '1433',
  }),
  define('mongodb', {
    label: msg`MongoDB`,
    pickerOrder: 9,
    server: true,
    defaultPort: '27017',
    explain: 'passthrough',
  }),
  define('redis', {
    label: msg`Redis`,
    pickerOrder: 10,
    server: true,
    defaultPort: '6379',
    explain: 'passthrough',
  }),
  define('cassandra', {
    label: msg`Cassandra`,
    pickerOrder: 11,
    server: true,
    defaultPort: '9042',
    explain: 'passthrough',
  }),
  define('elasticsearch', {
    label: msg`Elasticsearch`,
    pickerOrder: 12,
    server: true,
    defaultPort: '9200',
    explain: 'passthrough',
  }),
  define('postgres', {
    label: 'Postgres',
    pickerOrder: 13,
    ...postgresFamily,
  }),
  define('clickhouse', {
    label: 'Clickhouse',
    pickerOrder: 14,
    icon: 'clickhouse',
    ident: 'backtick',
    like: 'like',
    formatter: 'clickhouse',
    sample: 'clickhouse',
    describe: 'clickhouse',
    schemaList: 'clickhouse',
    server: true,
    defaultPort: '8123',
  }),
  define('file', {
    label: 'File',
    picker: false,
    pickerOrder: 100,
    ...duckdbEngine,
    icon: 'duckdb',
    cast: 'char',
    caps: FILE_CAPS,
    server: false,
  }),
];

const BY_ID = new Map(DIALECT_PROFILES.map((profile) => [profile.id, profile]));

const FALLBACK: DialectProfile = define('generic', {
  label: 'SQL',
  picker: false,
  pickerOrder: 1000,
  caps: QUERY_ONLY,
  functionFamily: 'duckdb',
  keywordFamily: 'duckdb',
  sample: 'random',
});

export function findDialectProfile(
  dialect: string | undefined | null,
): DialectProfile | undefined {
  if (!dialect) return undefined;
  return BY_ID.get(dialect.toLowerCase());
}

/** Profile for a saved dialect id. Unknown ids get a generic SQL profile. */
export function dialectProfile(
  dialect: string | undefined | null,
): DialectProfile {
  return findDialectProfile(dialect) ?? FALLBACK;
}

export function pickerDialects(): DialectProfile[] {
  return DIALECT_PROFILES.filter((profile) => profile.picker).sort(
    (a, b) => a.pickerOrder - b.pickerOrder,
  );
}

export function quoteSqlIdent(
  name: string,
  dialect: string | undefined | null,
  options?: { plain?: boolean },
): string {
  if (options?.plain && /^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
    return name;
  }
  const style = dialectProfile(dialect).ident;
  if (style === 'bracket') {
    return `[${name.replaceAll(']', ']]')}]`;
  }
  const quote = style === 'backtick' ? '`' : '"';
  return `${quote}${name.replaceAll(quote, quote + quote)}${quote}`;
}

export function quoteTableExpr(tableExpr: string, dialect: string): string {
  const text = tableExpr.trim();
  if (text.includes('(') || text.includes(' ') || text.startsWith('(')) {
    return text;
  }
  const parts = text.split('.').filter((part) => part.length > 0);
  const relation =
    dialectProfile(dialect).dropDatabaseSegment && parts.length >= 3
      ? parts.slice(1)
      : parts;
  return relation.map((part) => quoteSqlIdent(part, dialect)).join('.');
}
