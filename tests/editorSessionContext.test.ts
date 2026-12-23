import { describe, expect, it } from 'vitest';

import {
  completionDefaultNamespace,
  dialectShowsDatabase,
  dialectShowsSchema,
  listEditorDatabases,
  listEditorSchemas,
  resolveEditorSession,
  sessionAfterDatabaseChange,
  sessionFromTablePath,
} from '@/lib/editorSessionContext';
import type { DBType } from '@/stores/dbList';
import type { TreeNode } from '@/types';

function db(partial: Partial<DBType> & Pick<DBType, 'id' | 'dialect'>): DBType {
  return {
    displayName: partial.displayName ?? partial.dialect,
    data: { name: 'root', path: 'root', type: 'root', children: [] },
    ...partial,
  } as DBType;
}

const postgresTree: TreeNode = {
  name: 'pg',
  path: 'pg',
  type: 'root',
  children: [
    {
      name: 'app',
      path: 'app',
      type: 'database',
      children: [
        { name: 'public', path: 'app.public', type: 'schema' },
        { name: 'sales', path: 'app.sales', type: 'schema' },
      ],
    },
    {
      name: 'analytics',
      path: 'analytics',
      type: 'database',
      children: [{ name: 'mart', path: 'analytics.mart', type: 'schema' }],
    },
    {
      name: 'hidden',
      path: 'hidden',
      type: 'database',
      children: [{ name: 'public', path: 'hidden.public', type: 'schema' }],
    },
  ],
};

describe('editorSessionContext', () => {
  it('shows database except for file-like dialects, schema only when the dialect has one', () => {
    expect(dialectShowsDatabase('mysql')).toBe(true);
    expect(dialectShowsDatabase('folder')).toBe(false);
    expect(dialectShowsSchema('postgres')).toBe(true);
    expect(dialectShowsSchema('duckdb')).toBe(true);
    expect(dialectShowsSchema('mysql')).toBe(false);
  });

  it('lists visible postgres databases and schemas for the selected database', () => {
    const conn = db({
      id: 'pg1',
      dialect: 'postgres',
      data: postgresTree,
      visibleDatabases: ['app', 'analytics'],
      config: {
        dialect: 'postgres',
        host: 'h',
        port: '5432',
        username: 'u',
        password: '',
        database: 'app',
      },
    });
    expect(listEditorDatabases(conn)).toEqual(['analytics', 'app']);
    expect(listEditorSchemas(conn, 'app')).toEqual(['public', 'sales']);
    expect(listEditorSchemas(conn, 'analytics')).toEqual(['mart']);
  });

  it('resolves defaults from the tab, then the connection database, then public', () => {
    const conn = db({
      id: 'pg1',
      dialect: 'postgres',
      data: postgresTree,
      config: {
        dialect: 'postgres',
        host: 'h',
        port: '5432',
        username: 'u',
        password: '',
        database: 'app',
      },
    });
    expect(resolveEditorSession({}, conn)).toMatchObject({
      database: 'app',
      schema: 'public',
      showDatabase: true,
      showSchema: true,
    });
    expect(
      resolveEditorSession({ database: 'analytics', schema: 'mart' }, conn),
    ).toMatchObject({
      database: 'analytics',
      schema: 'mart',
    });
  });

  it('resets schema when the database changes', () => {
    const conn = db({
      id: 'pg1',
      dialect: 'postgres',
      data: postgresTree,
    });
    expect(sessionAfterDatabaseChange(conn, 'analytics')).toEqual({
      database: 'analytics',
      schema: 'mart',
    });
  });

  it('lists duckdb schemas from tableSchemas and hides mysql schema', () => {
    const duck = db({
      id: 'd1',
      dialect: 'duckdb',
      data: {
        name: 'sales',
        path: 'sales',
        type: 'root',
        children: [{ name: 'sales', path: 'sales', type: 'database' }],
      },
      tableSchemas: {
        sales: {
          main: { orders: [] },
          staging: { raw: [] },
        },
      },
    });
    expect(listEditorSchemas(duck, 'sales')).toEqual(['main', 'staging']);
    expect(resolveEditorSession({}, duck).schema).toBe('main');

    const mysql = db({
      id: 'm1',
      dialect: 'mysql',
      data: {
        name: 'mysql',
        path: 'mysql',
        type: 'root',
        children: [
          { name: 'shop', path: 'shop', type: 'database' },
          { name: 'crm', path: 'crm', type: 'database' },
        ],
      },
    });
    expect(listEditorSchemas(mysql, 'shop')).toEqual([]);
    expect(resolveEditorSession({}, mysql)).toMatchObject({
      showDatabase: true,
      showSchema: false,
      database: 'crm',
    });
  });

  it('parses table paths and picks the completion namespace', () => {
    expect(sessionFromTablePath('postgres', 'app.sales.orders')).toEqual({
      database: 'app',
      schema: 'sales',
    });
    expect(sessionFromTablePath('mysql', 'shop.orders')).toEqual({
      database: 'shop',
    });
    expect(
      completionDefaultNamespace('postgres', {
        database: 'app',
        schema: 'sales',
      }),
    ).toBe('sales');
    expect(
      completionDefaultNamespace('mysql', { database: 'shop' }, 'other'),
    ).toBe('shop');
  });
});
