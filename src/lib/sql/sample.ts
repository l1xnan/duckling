import { dialectProfile } from '@/lib/dialectProfile';
import { quoteTableExpr } from '@/lib/sql/countByColumn';

/**
 * Build a sample-browse SQL for the dialect.
 * Prefers TABLESAMPLE when available; falls back to ORDER BY random LIMIT.
 */
export function buildSampleSql(opts: {
  tableExpr: string;
  dialect: string;
  limit?: number;
}): string {
  const dialect = (opts.dialect || 'generic').toLowerCase();
  const from = quoteTableExpr(opts.tableExpr, dialect);
  const lim = opts.limit ?? 100;
  switch (dialectProfile(dialect).sample) {
    case 'tablesample':
      return `SELECT * FROM ${from} TABLESAMPLE SYSTEM (1) LIMIT ${lim}`;
    case 'duckdb':
      return `SELECT * FROM ${from} USING SAMPLE ${lim} ROWS`;
    case 'clickhouse':
      return `SELECT * FROM ${from} SAMPLE 0.01 LIMIT ${lim}`;
    case 'rand':
      return `SELECT * FROM ${from} ORDER BY RAND() LIMIT ${lim}`;
    case 'top':
      return `SELECT TOP ${lim} * FROM ${from} ORDER BY NEWID()`;
    case 'limit':
      return `SELECT * FROM ${from} LIMIT ${lim}`;
    case 'random':
      return `SELECT * FROM ${from} ORDER BY RANDOM() LIMIT ${lim}`;
  }
}

export function buildExplainSql(
  sourceSql: string,
  dialect: string,
  analyze = false,
): string {
  const inner = sourceSql.trim().replace(/;+\s*$/, '');
  switch (dialectProfile(dialect).explain) {
    case 'mysql':
      return analyze ? `EXPLAIN ANALYZE ${inner}` : `EXPLAIN ${inner}`;
    case 'postgres':
      return analyze ? `EXPLAIN (ANALYZE, BUFFERS) ${inner}` : `EXPLAIN ${inner}`;
    case 'passthrough':
      return inner;
    case 'plain':
      return `EXPLAIN ${inner}`;
  }
}
