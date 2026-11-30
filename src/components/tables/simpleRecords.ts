import { Utf8 } from '@apache-arrow/ts';

import type { OrderByType, SchemaType } from '@/stores/dataset';

const textType = new Utf8();

export function schemaFromRecords(rows: unknown[]): SchemaType[] {
  const first = (rows[0] ?? {}) as Record<string, unknown>;
  return Object.keys(first)
    .filter((key) => key !== '__raw')
    .map((name) => ({
      name,
      dataType: textType,
      nullable: true,
      metadata: null,
      type: 'VARCHAR',
    }));
}

function compareValues(left: unknown, right: unknown): number {
  if (left == null && right == null) return 0;
  if (left == null) return 1;
  if (right == null) return -1;
  if (typeof left === 'number' && typeof right === 'number') {
    return left - right;
  }
  return String(left).localeCompare(String(right), undefined, {
    numeric: true,
    sensitivity: 'base',
  });
}

export function sortRecords<T>(rows: T[], orderBy?: OrderByType): T[] {
  if (!orderBy) return rows;
  const direction = orderBy.desc ? -1 : 1;
  return [...rows].sort((a, b) => {
    const left = (a as Record<string, unknown>)?.[orderBy.name];
    const right = (b as Record<string, unknown>)?.[orderBy.name];
    const compared = compareValues(left, right);
    if (left == null || right == null) return compared;
    return compared * direction;
  });
}
