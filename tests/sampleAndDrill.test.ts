import { describe, expect, it } from 'vitest';

import {
  buildCellPredicate,
  buildCellWhere,
  buildFilteredSubquerySql,
  mergeWhere,
} from '@/lib/sql/drillDown';
import { buildExplainSql, buildSampleSql } from '@/lib/sql/sample';

describe('buildSampleSql', () => {
  it('uses dialect-specific sampling', () => {
    expect(buildSampleSql({ tableExpr: 't', dialect: 'postgres' })).toContain(
      'TABLESAMPLE',
    );
    expect(buildSampleSql({ tableExpr: 't', dialect: 'duckdb' })).toContain(
      'USING SAMPLE',
    );
    expect(buildSampleSql({ tableExpr: 't', dialect: 'mysql' })).toContain(
      'RAND()',
    );
    expect(buildSampleSql({ tableExpr: 'public.t', dialect: 'sqlite' })).toContain(
      'RANDOM()',
    );
  });
});

describe('buildExplainSql', () => {
  it('prefixes EXPLAIN and strips semicolon', () => {
    expect(buildExplainSql('select 1;', 'postgres')).toBe('EXPLAIN select 1');
    expect(buildExplainSql('select 1', 'postgres', true)).toContain(
      'EXPLAIN (ANALYZE',
    );
  });
});

describe('drill-down predicates', () => {
  it('builds equality / null / boolean', () => {
    expect(buildCellPredicate('status', 'open', 'postgres')).toBe(
      `"status" = 'open'`,
    );
    expect(buildCellPredicate('n', 3, 'postgres')).toBe('"n" = 3');
    expect(buildCellPredicate('x', null, 'mysql')).toBe('`x` IS NULL');
    expect(buildCellPredicate('f', true, 'postgres')).toBe('"f" = TRUE');
    expect(buildCellPredicate('f', true, 'mysql')).toBe('`f` = 1');
  });

  it('copies a cell predicate without a WHERE keyword', () => {
    expect(buildCellWhere('status', "o'pen", 'eq', 'postgres')).toBe(
      `"status" = 'o''pen'`,
    );
    expect(buildCellWhere('n', 3, 'neq', 'mysql')).toBe('`n` <> 3');
    expect(buildCellWhere('n', 3, 'gt', 'postgres')).toBe('"n" > 3');
    expect(buildCellWhere('n', 3, 'lt', 'postgres')).toBe('"n" < 3');
    expect(buildCellWhere('name', 'a_b', 'like', 'postgres')).toBe(
      `"name" LIKE '%a_b%'`,
    );
    expect(buildCellWhere('name', "a'b", 'notLike', 'sqlite')).toBe(
      `"name" NOT LIKE '%a''b%'`,
    );
    expect(buildCellWhere('x', null, 'eq', 'mysql')).toBe('`x` IS NULL');
    expect(buildCellWhere('x', null, 'neq', 'mysql')).toBe('`x` IS NOT NULL');
    expect(buildCellWhere('x', null, 'like', 'postgres')).toBe('"x" IS NULL');
    expect(buildCellWhere('x', null, 'notLike', 'postgres')).toBe(
      '"x" IS NOT NULL',
    );
    expect(buildCellWhere('n', null, 'gt', 'postgres')).toBe('"n" > NULL');
    expect(buildCellWhere('f', true, 'neq', 'mysql')).toBe('`f` <> 1');
    expect(buildCellWhere('n', 3, 'like', 'postgres')).toBe(`"n" LIKE '%3%'`);
  });

  it('merges WHERE with AND', () => {
    expect(mergeWhere(undefined, 'a = 1')).toBe('a = 1');
    expect(mergeWhere('b > 0', 'a = 1')).toBe('(b > 0) AND (a = 1)');
  });

  it('wraps a statement with an extra predicate', () => {
    expect(buildFilteredSubquerySql('SELECT * FROM t;', '"status" = \'open\'')).toBe(
      'SELECT * FROM (\nSELECT * FROM t\n) AS __filter_src WHERE "status" = \'open\'',
    );
    expect(buildFilteredSubquerySql('SELECT 1', '   ')).toBe('SELECT 1');
  });
});
