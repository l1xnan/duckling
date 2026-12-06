import { describe, expect, it } from 'vitest';

import {
  MAX_SCHEMA_REFRESH_MINUTES,
  resolveSchemaRefreshMinutes,
} from '@/lib/schemaRefresh';
import { toDialectConfig } from '@/pages/sidebar/dialog/DatabaseDialog';
import type { ConnectionFormValues } from '@/pages/sidebar/dialog/DatabaseDialog';

describe('resolveSchemaRefreshMinutes', () => {
  it('treats missing, invalid, and non-positive values as off', () => {
    expect(resolveSchemaRefreshMinutes(undefined)).toBe(0);
    expect(resolveSchemaRefreshMinutes(null)).toBe(0);
    expect(resolveSchemaRefreshMinutes(Number.NaN)).toBe(0);
    expect(resolveSchemaRefreshMinutes(0)).toBe(0);
    expect(resolveSchemaRefreshMinutes(-3)).toBe(0);
  });

  it('rounds positive minutes and clamps to one day', () => {
    expect(resolveSchemaRefreshMinutes(1.4)).toBe(1);
    expect(resolveSchemaRefreshMinutes(15.6)).toBe(16);
    expect(resolveSchemaRefreshMinutes(0.2)).toBe(1);
    expect(resolveSchemaRefreshMinutes(MAX_SCHEMA_REFRESH_MINUTES + 30)).toBe(
      MAX_SCHEMA_REFRESH_MINUTES,
    );
  });
});

describe('toDialectConfig', () => {
  it('omits connection-only fields from the dialect payload', () => {
    const values = {
      dialect: 'mysql',
      host: '127.0.0.1',
      port: '3306',
      username: 'root',
      password: '',
      database: 'app',
      displayName: 'local',
      visibleDatabases: ['app'],
      schemaRefreshMinutes: 15,
    } satisfies ConnectionFormValues;

    const config = toDialectConfig(values);
    expect(config).toEqual({
      dialect: 'mysql',
      host: '127.0.0.1',
      port: '3306',
      username: 'root',
      password: '',
      database: 'app',
    });
    expect(config).not.toHaveProperty('schemaRefreshMinutes');
    expect(config).not.toHaveProperty('displayName');
    expect(config).not.toHaveProperty('visibleDatabases');
  });
});
