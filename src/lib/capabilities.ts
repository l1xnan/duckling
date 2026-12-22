/**
 * Frontend mirror of connector Caps (connector/src/dialect/capabilities.rs).
 * Used for sync UI gating without an extra IPC round-trip.
 */

import { dialectProfile } from '@/lib/dialectProfile';

export type Capability =
  | 'query'
  | 'metadata'
  | 'paging'
  | 'export'
  | 'find'
  | 'drop_table'
  | 'execute'
  | 'table_browse';

/** Match Rust `caps_for_dialect`. Read from the static dialect profile. */
export function capsForDialect(dialect: string | undefined | null): Set<Capability> {
  return new Set(dialectProfile(dialect).caps);
}

export function hasCapability(
  dialect: string | undefined | null,
  cap: Capability,
): boolean {
  return capsForDialect(dialect).has(cap);
}

export function canExport(dialect: string | undefined | null): boolean {
  return hasCapability(dialect, 'export');
}

export function canDropTable(dialect: string | undefined | null): boolean {
  return hasCapability(dialect, 'drop_table');
}

export function canFind(dialect: string | undefined | null): boolean {
  return hasCapability(dialect, 'find');
}

export function canMetadata(dialect: string | undefined | null): boolean {
  return hasCapability(dialect, 'metadata');
}

export function canTableBrowse(dialect: string | undefined | null): boolean {
  return hasCapability(dialect, 'table_browse');
}

/** Whether a non-zero ArrowResponse code should be treated as an error. */
export function isQueryErrorCode(code: number | undefined | null): boolean {
  return code != null && code !== 0;
}
