import { describe, expect, it } from 'vitest';

import {
  detectDownloadTarget,
  matchReleaseAssets,
} from '../website/theme/components/downloadTargets';

describe('matchReleaseAssets', () => {
  it('maps the latest release filenames and ignores signatures', () => {
    const hrefs = matchReleaseAssets([
      {
        name: 'Duckling_0.61.0_x64-setup.exe',
        browser_download_url: 'https://example.com/setup.exe',
      },
      {
        name: 'Duckling_0.61.0_x64-setup.exe.sig',
        browser_download_url: 'https://example.com/setup.exe.sig',
      },
      {
        name: 'Duckling_0.61.0_x64_en-US.msi',
        browser_download_url: 'https://example.com/setup.msi',
      },
      {
        name: 'Duckling_0.61.0_aarch64.dmg',
        browser_download_url: 'https://example.com/arm.dmg',
      },
      {
        name: 'Duckling_0.61.0_x64.dmg',
        browser_download_url: 'https://example.com/intel.dmg',
      },
      {
        name: 'Duckling_0.61.0_amd64.AppImage',
        browser_download_url: 'https://example.com/app.AppImage',
      },
      {
        name: 'Duckling_0.61.0_amd64.deb',
        browser_download_url: 'https://example.com/app.deb',
      },
      {
        name: 'Duckling-0.61.0-1.x86_64.rpm',
        browser_download_url: 'https://example.com/app.rpm',
      },
      {
        name: 'latest.json',
        browser_download_url: 'https://example.com/latest.json',
      },
    ]);

    expect(hrefs).toEqual({
      windows: 'https://example.com/setup.exe',
      'windows-msi': 'https://example.com/setup.msi',
      'mac-arm': 'https://example.com/arm.dmg',
      'mac-intel': 'https://example.com/intel.dmg',
      'linux-appimage': 'https://example.com/app.AppImage',
      'linux-deb': 'https://example.com/app.deb',
      'linux-rpm': 'https://example.com/app.rpm',
    });
  });
});

describe('detectDownloadTarget', () => {
  it('defaults Windows, Apple Silicon, and a portable Linux build', () => {
    expect(
      detectDownloadTarget({
        userAgent: 'Mozilla/5.0 (Windows NT 10.0)',
        platform: 'Win32',
      }),
    ).toBe('windows');
    expect(
      detectDownloadTarget({
        userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)',
        platform: 'MacIntel',
      }),
    ).toBe('mac-arm');
    expect(
      detectDownloadTarget({
        userAgent: 'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7)',
        platform: 'MacIntel',
        architecture: 'x86',
      }),
    ).toBe('mac-intel');
    expect(
      detectDownloadTarget({
        userAgent: 'Mozilla/5.0 (X11; Linux x86_64)',
        platform: 'Linux x86_64',
      }),
    ).toBe('linux-appimage');
  });
});
