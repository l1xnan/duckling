import { describe, expect, it } from 'vitest';

import { schemaFromRecords, sortRecords } from '@/components/tables/simpleRecords';

describe('schema list records', () => {
  it('builds a text column for each field except the raw payload', () => {
    const schema = schemaFromRecords([{ name: 'users', __raw: { name: 'users' }, rows: 2 }]);
    expect(schema.map((column) => column.name)).toEqual(['name', 'rows']);
    expect(schema.every((column) => column.type === 'VARCHAR')).toBe(true);
  });

  it('sorts numbers and keeps empty values last', () => {
    const rows = [
      { name: 'b', rows: 2 },
      { name: 'a', rows: null },
      { name: 'c', rows: 10 },
    ];
    expect(sortRecords(rows, { name: 'rows', desc: false }).map((row) => row.name)).toEqual([
      'b',
      'c',
      'a',
    ]);
    expect(sortRecords(rows, { name: 'rows', desc: true }).map((row) => row.name)).toEqual([
      'c',
      'b',
      'a',
    ]);
  });

  it('sorts names without regard to case', () => {
    const rows = [{ name: 'b' }, { name: 'A' }];
    expect(sortRecords(rows, { name: 'name', desc: false }).map((row) => row.name)).toEqual([
      'A',
      'b',
    ]);
  });
});
