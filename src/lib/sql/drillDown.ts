import { quoteIdent } from '@/lib/sql/countByColumn';
import { wrapSqlAsAliasedSubquery } from '@/lib/sql/wrapSubquery';

export type CellFilterOp = 'eq' | 'neq' | 'gt' | 'lt' | 'like' | 'notLike';

const CELL_FILTER_OPS: readonly CellFilterOp[] = [
  'eq',
  'neq',
  'gt',
  'lt',
  'like',
  'notLike',
];

const FILTER_OP_SQL: Record<CellFilterOp, string> = {
  eq: '=',
  neq: '<>',
  gt: '>',
  lt: '<',
  like: 'LIKE',
  notLike: 'NOT LIKE',
};

export function isCellFilterOp(value: string): value is CellFilterOp {
  return (CELL_FILTER_OPS as readonly string[]).includes(value);
}

function sqlLiteral(value: unknown, dialect: string): string {
  if (typeof value === 'number' && Number.isFinite(value)) {
    return String(value);
  }
  if (typeof value === 'bigint') {
    return value.toString();
  }
  if (typeof value === 'boolean') {
    const d = dialect.toLowerCase();
    if (d === 'mysql' || d === 'mariadb' || d === 'tidb' || d === 'sqlite' || d === 'mssql') {
      return value ? '1' : '0';
    }
    return value ? 'TRUE' : 'FALSE';
  }
  return `'${String(value).replaceAll("'", "''")}'`;
}

/** LIKE pattern: the cell text with a wildcard on each side. */
function likeLiteral(value: unknown): string {
  return `'%${String(value).replaceAll("'", "''")}%'`;
}

/**
 * Predicate for one cell: `column` compared with its raw value.
 * Null uses `IS NULL` / `IS NOT NULL` for equality and LIKE; other operators
 * keep the operator and a NULL literal. LIKE and NOT LIKE wrap the value with `%`.
 */
export function buildCellFilter(
  column: string,
  value: unknown,
  op: CellFilterOp,
  dialect: string,
): string {
  const col = quoteIdent(column, dialect);
  if (value === null || value === undefined) {
    if (op === 'neq' || op === 'notLike') return `${col} IS NOT NULL`;
    if (op === 'eq' || op === 'like') return `${col} IS NULL`;
    return `${col} ${FILTER_OP_SQL[op]} NULL`;
  }
  if (op === 'like' || op === 'notLike') {
    return `${col} ${FILTER_OP_SQL[op]} ${likeLiteral(value)}`;
  }
  return `${col} ${FILTER_OP_SQL[op]} ${sqlLiteral(value, dialect)}`;
}

/** Predicate copied from the cell filter menu, without a WHERE keyword. */
export function buildCellWhere(
  column: string,
  value: unknown,
  op: CellFilterOp,
  dialect: string,
): string {
  return buildCellFilter(column, value, op, dialect);
}

/**
 * Build a single equality (or IS NULL) predicate for drill-down from a cell.
 */
export function buildCellPredicate(
  column: string,
  value: unknown,
  dialect: string,
): string {
  return buildCellFilter(column, value, 'eq', dialect);
}

/** Merge a new predicate into an existing WHERE string with AND. */
export function mergeWhere(existing: string | undefined, predicate: string): string {
  const prev = (existing ?? '').trim();
  if (!prev) return predicate;
  if (!predicate.trim()) return prev;
  return `(${prev}) AND (${predicate})`;
}

/** Wrap a statement so an extra predicate filters its result rows. */
export function buildFilteredSubquerySql(sourceSql: string, where: string): string {
  const predicate = where.trim();
  const source = sourceSql.trim();
  if (!predicate) return source;
  return `SELECT * FROM ${wrapSqlAsAliasedSubquery(source, '__filter_src')} WHERE ${predicate}`;
}
