import type { DialectType } from '@/stores/dbList';

export const MYSQL_FAMILY_DIALECTS = ['mysql', 'mariadb', 'tidb'] as const;
export const POSTGRES_FAMILY_DIALECTS = ['postgres', 'cockroachdb'] as const;
export const SERVER_DIALECTS = [
  'mysql',
  'mariadb',
  'tidb',
  'postgres',
  'cockroachdb',
  'clickhouse',
  'mssql',
  'mongodb',
  'redis',
  'cassandra',
  'elasticsearch',
] as const;

export type ServerDialect = (typeof SERVER_DIALECTS)[number];

export const DEFAULT_PORTS: Record<ServerDialect, string> = {
  mysql: '3306',
  mariadb: '3306',
  tidb: '4000',
  postgres: '5432',
  cockroachdb: '26257',
  clickhouse: '8123',
  mssql: '1433',
  mongodb: '27017',
  redis: '6379',
  cassandra: '9042',
  elasticsearch: '9200',
};

export function isServerDialect(
  dialect: string | undefined | null,
): dialect is ServerDialect {
  return SERVER_DIALECTS.includes(dialect as ServerDialect);
}

export function isMysqlFamily(dialect: string | undefined | null): boolean {
  return MYSQL_FAMILY_DIALECTS.includes(
    dialect as (typeof MYSQL_FAMILY_DIALECTS)[number],
  );
}

export function isPostgresFamily(dialect: string | undefined | null): boolean {
  return POSTGRES_FAMILY_DIALECTS.includes(
    dialect as (typeof POSTGRES_FAMILY_DIALECTS)[number],
  );
}

export function defaultPortFor(dialect: DialectType | string | undefined): string {
  if (dialect && dialect in DEFAULT_PORTS) {
    return DEFAULT_PORTS[dialect as ServerDialect];
  }
  return '';
}
