import { describe, expect, it } from 'vitest';

import { capsForDialect } from '@/lib/capabilities';
import {
  dialectProfile,
  findDialectProfile,
  quoteSqlIdent,
} from '@/lib/dialectProfile';
import { buildExplainSql, buildSampleSql } from '@/lib/sql/sample';

describe('dialect profile', () => {
  it('resolves old and new dialects without a live connection', () => {
    expect(findDialectProfile('mysql')?.ident).toBe('backtick');
    expect(findDialectProfile('postgres')?.ssl).toBe(true);
    expect(findDialectProfile('mariadb')?.functionFamily).toBe('mysql');
    expect(findDialectProfile('tidb')?.defaultPort).toBe('4000');
    expect(findDialectProfile('cockroachdb')?.sample).toBe('tablesample');
    expect(findDialectProfile('mongodb')?.explain).toBe('passthrough');
    expect(findDialectProfile('elasticsearch')?.defaultPort).toBe('9200');
    expect(findDialectProfile(undefined)).toBeUndefined();
  });

  it('keeps the same profile when the id is all the UI has', () => {
    const before = dialectProfile('redis');
    const after = dialectProfile('redis');
    expect(after).toBe(before);
    expect(after.defaultPort).toBe('6379');
    expect(capsForDialect('redis').has('export')).toBe(true);
  });

  it('uses one quoting style for SQL and completion', () => {
    expect(quoteSqlIdent('user name', 'postgres')).toBe('"user name"');
    expect(quoteSqlIdent('user name', 'mysql')).toBe('`user name`');
    expect(quoteSqlIdent('a]b', 'mssql')).toBe('[a]]b]');
    expect(quoteSqlIdent('id', 'cassandra', { plain: true })).toBe('id');
  });

  it('new dialects follow their protocol family', () => {
    expect(buildSampleSql({ tableExpr: 'items', dialect: 'tidb' })).toContain('RAND()');
    expect(buildSampleSql({ tableExpr: 'items', dialect: 'cockroachdb' })).toContain(
      'TABLESAMPLE',
    );
    expect(buildSampleSql({ tableExpr: 'users', dialect: 'mongodb' })).toContain('LIMIT');
    expect(buildExplainSql('select 1', 'mariadb', true)).toBe('EXPLAIN ANALYZE select 1');
    expect(buildExplainSql('select 1', 'cassandra')).toBe('select 1');
  });
});
