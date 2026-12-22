import type { DialectType } from '@/stores/dbList';

import {
  DIALECT_PROFILES,
  dialectProfile,
  findDialectProfile,
} from '@/lib/dialectProfile';

export const MYSQL_FAMILY_DIALECTS = ['mysql', 'mariadb', 'tidb'] as const;
export const POSTGRES_FAMILY_DIALECTS = ['postgres', 'cockroachdb'] as const;

export const SERVER_DIALECTS = DIALECT_PROFILES.filter((profile) => profile.server).map(
  (profile) => profile.id,
);

export type ServerDialect = (typeof SERVER_DIALECTS)[number];

export const DEFAULT_PORTS: Record<string, string> = Object.fromEntries(
  DIALECT_PROFILES.filter((profile) => profile.server).map((profile) => [
    profile.id,
    profile.defaultPort,
  ]),
);

export function isServerDialect(
  dialect: string | undefined | null,
): dialect is ServerDialect {
  return findDialectProfile(dialect)?.server === true;
}

export function isMysqlFamily(dialect: string | undefined | null): boolean {
  return findDialectProfile(dialect)?.functionFamily === 'mysql';
}

export function isPostgresFamily(dialect: string | undefined | null): boolean {
  const profile = findDialectProfile(dialect);
  return profile?.functionFamily === 'postgres' && profile.ident === 'double';
}

export function defaultPortFor(dialect: DialectType | string | undefined): string {
  return findDialectProfile(dialect)?.defaultPort ?? '';
}

export { dialectProfile };
