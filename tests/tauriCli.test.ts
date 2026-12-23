import { describe, expect, it } from 'vitest';

import { argsRequestDuckdbBundled, withBundledDuckdbConfig } from '../scripts/tauri';

describe('tauri CLI wrapper', () => {
  it('leaves default download-lib builds unchanged', () => {
    expect(withBundledDuckdbConfig(['build'])).toEqual(['build']);
    expect(argsRequestDuckdbBundled(['dev', '--features', 'custom-protocol'])).toBe(false);
  });

  it('appends the shared bundled config when duckdb-bundled is requested', () => {
    expect(withBundledDuckdbConfig(['build', '--features', 'duckdb-bundled'])).toEqual([
      'build',
      '--features',
      'duckdb-bundled',
      '--config',
      'src-tauri/tauri.bundled.conf.json',
    ]);
    expect(
      withBundledDuckdbConfig(['build', '--features=custom-protocol,duckdb-bundled']),
    ).toEqual([
      'build',
      '--features=custom-protocol,duckdb-bundled',
      '--config',
      'src-tauri/tauri.bundled.conf.json',
    ]);
    expect(withBundledDuckdbConfig(['build', '--', '--features', 'duckdb-bundled'])).toEqual([
      'build',
      '--',
      '--features',
      'duckdb-bundled',
      '--config',
      'src-tauri/tauri.bundled.conf.json',
    ]);
  });

  it('does not append the bundled config twice', () => {
    const args = ['build', '--features', 'duckdb-bundled', '--config', 'src-tauri/tauri.bundled.conf.json'];
    expect(withBundledDuckdbConfig(args)).toEqual(args);
  });
});
