import { beforeAll, describe, expect, it } from 'vitest';

import { Parser } from '@/ast';
import {
  ContextType,
  analyzeContext,
  classifyQualifier,
  makeSuggestions,
  quoteIdent,
  refineContext,
  type CompleteMetaType,
} from '@/ast/analyze';
import { completionSortText } from '@/components/editor/dialectSuggestions';

const meta: CompleteMetaType = {
  defaultDatabase: 'app',
  tables: {
    app: {
      users: [
        { name: 'id', type: 'INTEGER' },
        { name: 'name', type: 'VARCHAR' },
      ],
      orders: [
        { name: 'id', type: 'INTEGER' },
        { name: 'user_id', type: 'INTEGER' },
      ],
    },
    other: {
      logs: [{ name: 'id', type: 'INTEGER' }],
    },
  },
  tableSchemas: {
    memory: {
      main: {
        users: [{ name: 'id', type: 'INTEGER' }],
      },
      analytics: {
        events: [{ name: 'id', type: 'BIGINT' }],
      },
    },
    public: {
      public: {
        accounts: [{ name: 'id', type: 'INTEGER' }],
      },
    },
  },
};

describe('analyzeSqlContext', () => {
  let parser: Parser;
  beforeAll(async () => {
    parser = await Parser.load(
      'node_modules/@l1xnan/tree-sitter-sql/tree-sitter-sql.wasm',
    );
  });

  function at(sql: string) {
    const position = sql.indexOf('_');
    return analyzeContext(parser, sql, position);
  }

  it('select * from db1._ qualifies the schema', () => {
    const ctx = at('select * from db1._');
    expect(ctx?.type).toBe(ContextType.TABLE);
    expect(ctx?.qualified).toBe(true);
    expect(ctx?.schema).toBe('db1');
  });

  it('select * from db1.schema1._ keeps catalog and schema', () => {
    const ctx = at('select * from db1.schema1._');
    expect(ctx?.type).toBe(ContextType.TABLE);
    expect(ctx?.database).toBe('db1');
    expect(ctx?.schema).toBe('schema1');
    expect(ctx?.qualified).toBe(true);
  });

  it('select * from tbl0 join tbl1 as t1 on _ suggests columns', () => {
    const ctx = at('select * from tbl0 join tbl1 as t1 on _');
    expect(ctx?.type).toBe(ContextType.COLUMN);
    expect(ctx?.stmt).toBe('join_condition');
    expect(ctx?.tablesInScope?.map((table) => table.name ?? table.alias)).toEqual(
      expect.arrayContaining(['tbl0', 'tbl1']),
    );
  });

  it('select * from tbl0 join tbl1 as t1 on t1._ filters to the alias', () => {
    const ctx = at('select * from tbl0 join tbl1 as t1 on t1._');
    expect(ctx?.type).toBe(ContextType.COLUMN);
    expect(ctx?.qualified).toBe(true);
    expect(ctx?.tablesInScope).toHaveLength(1);
    expect(ctx?.tablesInScope?.[0].alias).toBe('t1');
  });

  it('select a as total from t group by a having _ is a having column context', () => {
    const ctx = at('select a as total from t group by a having _');
    expect(ctx?.type).toBe(ContextType.COLUMN);
    expect(ctx?.stmt).toBe('having');
    expect(ctx?.selectAliases).toEqual(['total']);
  });

  it('select a as total from t group by _ keeps the select alias', () => {
    const ctx = at('select a as total from t group by _');
    expect(ctx?.stmt).toBe('group_by');
    expect(ctx?.selectAliases).toEqual(['total']);
  });

  it('insert into users (_) suggests that table\'s columns', () => {
    const ctx = at('insert into users (_)');
    expect(ctx?.type).toBe(ContextType.COLUMN);
    expect(ctx?.stmt).toBe('insert');
    expect(ctx?.tablesInScope?.[0].name).toBe('users');
  });

  it('insert into _ suggests tables', () => {
    const ctx = at('insert into _');
    expect(ctx?.type).toBe(ContextType.TABLE);
    expect(ctx?.stmt).toBe('insert');
  });

  it('update users set _ = 1 suggests columns', () => {
    const ctx = at('update users set _ = 1');
    expect(ctx?.type).toBe(ContextType.COLUMN);
    expect(ctx?.stmt).toBe('update');
    expect(ctx?.tablesInScope?.[0].name).toBe('users');
  });

  it('delete from _ suggests tables', () => {
    const ctx = at('delete from _');
    expect(ctx?.type).toBe(ContextType.TABLE);
    expect(ctx?.stmt).toBe('delete');
  });

  it('delete from users where _ suggests columns of users', () => {
    const ctx = at('delete from users where _');
    expect(ctx?.type).toBe(ContextType.COLUMN);
    expect(ctx?.tablesInScope?.[0].name).toBe('users');
  });

  it('with cte as (select id from users) select _ from cte exposes cte columns', () => {
    const ctx = at('with cte as (select id from users) select _ from cte');
    expect(ctx?.type).toBe(ContextType.COLUMN);
    const cte = ctx?.tablesInScope?.find((table) => table.name === 'cte');
    expect(cte?.cteColumns?.map((column) => column.name)).toEqual(['id']);
  });

  it('select _ from (select id from inner_t) s stays in the subquery scope', () => {
    const ctx = at('select _ from (select id from inner_t) s');
    expect(ctx?.type).toBe(ContextType.COLUMN);
    const names = ctx?.tablesInScope?.map((table) => table.name).filter(Boolean);
    expect(names).not.toContain('inner_t');
    const sub = ctx?.tablesInScope?.find((table) => table.alias === 's');
    expect(sub?.cteColumns?.map((column) => column.name)).toEqual(['id']);
  });

  it('select * from users u where _ includes the alias', () => {
    const ctx = at('select * from users u where _');
    expect(ctx?.tablesInScope?.[0].alias).toBe('u');
    expect(ctx?.tablesInScope?.[0].name).toBe('users');
  });
});

describe('makeSuggestions qualifiers and columns', () => {
  it('lists only the qualifier database after a dot', () => {
    const items = makeSuggestions(
      { type: ContextType.TABLE, stmt: 'from', schema: 'app', qualified: true },
      meta,
    );
    expect(items.map((item) => item.label).sort()).toEqual(['orders', 'users']);
  });

  it('lists schemas when a catalog has more than one', () => {
    const ctx = refineContext(
      {
        type: ContextType.TABLE,
        stmt: 'from',
        schema: 'memory',
        qualified: true,
      },
      meta,
    );
    expect(ctx.type).toBe(ContextType.SCHEMA);
    const items = makeSuggestions(ctx, meta);
    expect(items.map((item) => item.label).sort()).toEqual(['analytics', 'main']);
    expect(items.every((item) => item.type === ContextType.SCHEMA)).toBe(true);
  });

  it('lists tables under a non-default schema', () => {
    const items = makeSuggestions(
      {
        type: ContextType.TABLE,
        stmt: 'from',
        schema: 'analytics',
        qualified: true,
      },
      meta,
    );
    expect(items.map((item) => item.label)).toEqual(['events']);
  });

  it('ranks the current database ahead of other catalogs', () => {
    const items = makeSuggestions(
      { type: ContextType.TABLE, stmt: 'from', qualified: false },
      meta,
    );
    const users = items.find((item) => item.label === 'app.users');
    const logs = items.find((item) => item.label === 'other.logs');
    const events = items.find((item) => item.label === 'memory.analytics.events');
    expect(users?.sortGroup).toBe('1');
    expect(logs?.sortGroup).toBe('2');
    expect(events?.sortGroup).toBe('2');
    expect(completionSortText(users!)).toBe('1-app.users');
    expect(completionSortText(logs!)).toBe('2-other.logs');
  });

  it('qualifies ambiguous columns with the alias', () => {
    const items = makeSuggestions(
      {
        type: ContextType.COLUMN,
        stmt: 'select',
        tablesInScope: [
          { name: 'users', alias: 'u' },
          { name: 'orders', alias: 'o' },
        ],
      },
      meta,
    );
    const ids = items.filter((item) => item.label === 'id');
    expect(ids.map((item) => item.insertText).sort()).toEqual(['o.id', 'u.id']);
    expect(ids.map((item) => item.detail).sort()).toEqual([
      'orders.id · INTEGER',
      'users.id · INTEGER',
    ]);
    expect(items.some((item) => item.type === ContextType.ALIAS_TABLE && item.label === 'u')).toBe(
      true,
    );
  });

  it('quotes identifiers that need it for the dialect', () => {
    expect(quoteIdent('user name', 'postgres')).toBe('"user name"');
    expect(quoteIdent('user name', 'mysql')).toBe('`user name`');
    expect(quoteIdent('id', 'postgres')).toBe('id');
  });

  it('classifies an echoed postgres schema as tables', () => {
    expect(classifyQualifier(meta, 'public')).toEqual({
      kind: 'tables',
      database: 'public',
      schema: 'public',
    });
  });
});
