import { describe, expect, it } from 'vitest';

import {
  DEFAULT_PORTS,
  defaultPortFor,
  isMysqlFamily,
  isPostgresFamily,
  isServerDialect,
  SERVER_DIALECTS,
} from '@/lib/dialects';

describe('new database dialects', () => {
  it('lists the dialects added in this change', () => {
    for (const d of ['mariadb', 'tidb', 'cockroachdb', 'mssql', 'mongodb', 'redis', 'cassandra', 'elasticsearch']) {
      expect(isServerDialect(d)).toBe(true);
      expect(SERVER_DIALECTS).toContain(d);
      expect(defaultPortFor(d)).toBe(DEFAULT_PORTS[d as keyof typeof DEFAULT_PORTS]);
    }
  });

  it('groups protocol families', () => {
    expect(isMysqlFamily('mariadb')).toBe(true);
    expect(isMysqlFamily('tidb')).toBe(true);
    expect(isPostgresFamily('cockroachdb')).toBe(true);
  });
});
