/** Upper bound for automatic catalog refresh (one day). */
export const MAX_SCHEMA_REFRESH_MINUTES = 24 * 60;

/**
 * Minutes between automatic database/table reloads.
 * `0` (and any non-positive or invalid value) disables refresh.
 */
export function resolveSchemaRefreshMinutes(
  value: number | undefined | null,
): number {
  if (value == null || !Number.isFinite(value) || value <= 0) {
    return 0;
  }
  return Math.min(MAX_SCHEMA_REFRESH_MINUTES, Math.max(1, Math.round(value)));
}
