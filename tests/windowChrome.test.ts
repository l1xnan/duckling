import { describe, expect, it } from 'vitest';

import {
  formatWindowTitle,
  readPersistedWindowChrome,
  resolveTitleBarEditorTarget,
} from '@/lib/windowChrome';
import { resolveWindowChrome } from '@/stores/setting';

describe('resolveWindowChrome', () => {
  it('defaults to the custom title bar', () => {
    expect(resolveWindowChrome(undefined)).toBe('custom');
    expect(resolveWindowChrome(null)).toBe('custom');
    expect(resolveWindowChrome('custom')).toBe('custom');
    expect(resolveWindowChrome('other')).toBe('custom');
  });

  it('honors the native title bar preference', () => {
    expect(resolveWindowChrome('native')).toBe('native');
  });
});

describe('readPersistedWindowChrome', () => {
  it('reads zustand persist payloads', () => {
    expect(
      readPersistedWindowChrome(
        JSON.stringify({ state: { window_chrome: 'native' }, version: 0 }),
      ),
    ).toBe('native');
    expect(
      readPersistedWindowChrome(
        JSON.stringify({ state: { window_chrome: 'custom' }, version: 0 }),
      ),
    ).toBe('custom');
  });

  it('falls back to custom for missing or invalid storage', () => {
    expect(readPersistedWindowChrome(null)).toBe('custom');
    expect(readPersistedWindowChrome('')).toBe('custom');
    expect(readPersistedWindowChrome('{')).toBe('custom');
    expect(readPersistedWindowChrome(JSON.stringify({ state: {} }))).toBe(
      'custom',
    );
  });
});

describe('formatWindowTitle', () => {
  it('uses the app name when no tab is active', () => {
    expect(formatWindowTitle()).toBe('Duckling');
    expect(formatWindowTitle('')).toBe('Duckling');
    expect(formatWindowTitle('   ')).toBe('Duckling');
  });

  it('prefixes the active tab name', () => {
    expect(formatWindowTitle('sales.parquet')).toBe('sales.parquet — Duckling');
  });
});

describe('resolveTitleBarEditorTarget', () => {
  const dbList = [
    { id: 'a', displayName: 'Alpha' },
    { id: 'b', displayName: 'Beta' },
  ];

  it('prefers the selected connection', () => {
    expect(resolveTitleBarEditorTarget('b', dbList)).toEqual({
      dbId: 'b',
      displayName: 'Beta',
    });
  });

  it('falls back to the first connection', () => {
    expect(resolveTitleBarEditorTarget(null, dbList)).toEqual({
      dbId: 'a',
      displayName: 'Alpha',
    });
  });

  it('returns null when no connection is available', () => {
    expect(resolveTitleBarEditorTarget(undefined, [])).toBeNull();
  });
});
