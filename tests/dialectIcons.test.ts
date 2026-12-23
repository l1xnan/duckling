import { describe, expect, it } from 'vitest';

import {
  CockroachIcon,
  getTypeIcon,
  MariaDbIcon,
  MySqlIcon,
  PostgresIcon,
  TidbIcon,
} from '@/components/custom/Icons';

describe('dialect logos', () => {
  it('gives MariaDB, TiDB, and CockroachDB their own icons', () => {
    expect(getTypeIcon('mariadb')?.type).toBe(MariaDbIcon);
    expect(getTypeIcon('tidb')?.type).toBe(TidbIcon);
    expect(getTypeIcon('cockroachdb')?.type).toBe(CockroachIcon);
  });

  it('keeps MySQL and PostgreSQL on their own icons', () => {
    expect(getTypeIcon('mysql')?.type).toBe(MySqlIcon);
    expect(getTypeIcon('postgres')?.type).toBe(PostgresIcon);
  });
});
