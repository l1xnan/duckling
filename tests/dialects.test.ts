import { describe, expect, it } from 'vitest';

import {
  DEFAULT_PORTS,
  defaultPortFor,
  isMysqlFamily,
  isPostgresFamily,
  isServerDialect,
  SERVER_DIALECTS,
} from '@/lib/dialects';
import { quoteIdent } from '@/lib/sql/countByColumn';
import { buildSampleSql } from '@/lib/sql/sample';

describe('new database dialects', () => {
  it('lists eight added server dialects', () => {
    for (const d of [
      'mariadb',
      'tidb',
      'cockroachdb',
      'mssql',
      'mongodb',
      'redis',
      'cassandra',
      'elasticsearch',
    ]) {
      expect(isServerDialect(d)).toBe(true);
      expect(SERVER_DIALECTS).toContain(d);
      expect(defaultPortFor(d)).toBe(DEFAULT_PORTS[d as keyof typeof DEFAULT_PORTS]);
    }
  });

  it('groups mysql and postgres families', () => {
    expect(isMysqlFamily('mariadb')).toBe(true);
    expect(isMysqlFamily('tidb')).toBe(true);
    expect(isPostgresFamily('cockroachdb')).toBe(true);
    expect(isMysqlFamily('mongodb')).toBe(false);
  });

  it('quotes identifiers for SQL Server and CockroachDB', () => {
    expect(quoteIdent('order items', 'mssql')).toBe('[order items]');
    expect(quoteIdent('a]b', 'mssql')).toBe('[a]]b]');
    expect(quoteIdent('user', 'cockroachdb')).toBe('"user"');
    expect(quoteIdent('user', 'mariadb')).toBe('`user`');
  });

  it('builds dialect-specific sample SQL', () => {
    expect(buildSampleSql({ tableExpr: 'items', dialect: 'mssql', limit: 10 })).toContain(
      'TOP 10',
    );
    expect(buildSampleSql({ tableExpr: 'items', dialect: 'tidb' })).toContain('RAND()');
    expect(buildSampleSql({ tableExpr: 'users', dialect: 'mongodb' })).toContain(
      'FROM "users"',
    );
  });
});
