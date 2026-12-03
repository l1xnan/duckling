export const LATEST_RELEASE_URL =
  'https://github.com/l1xnan/Duckling/releases/latest';

export const LATEST_RELEASE_API =
  'https://api.github.com/repos/l1xnan/Duckling/releases/latest';

export type DownloadTarget =
  | 'windows'
  | 'windows-msi'
  | 'mac-arm'
  | 'mac-intel'
  | 'linux-appimage'
  | 'linux-deb'
  | 'linux-rpm';

export type ReleaseAsset = {
  name: string;
  browser_download_url: string;
};

const ASSET_TESTS: { id: DownloadTarget; test: (name: string) => boolean }[] = [
  { id: 'windows', test: (name) => name.endsWith('_x64-setup.exe') },
  { id: 'windows-msi', test: (name) => name.endsWith('.msi') },
  { id: 'mac-arm', test: (name) => name.endsWith('_aarch64.dmg') },
  { id: 'mac-intel', test: (name) => name.endsWith('_x64.dmg') },
  { id: 'linux-appimage', test: (name) => name.endsWith('.AppImage') },
  { id: 'linux-deb', test: (name) => name.endsWith('.deb') },
  { id: 'linux-rpm', test: (name) => name.endsWith('.rpm') },
];

export function matchReleaseAssets(
  assets: ReleaseAsset[],
): Partial<Record<DownloadTarget, string>> {
  const hrefs: Partial<Record<DownloadTarget, string>> = {};
  for (const asset of assets) {
    const match = ASSET_TESTS.find((item) => item.test(asset.name));
    if (!match || hrefs[match.id]) {
      continue;
    }
    hrefs[match.id] = asset.browser_download_url;
  }
  return hrefs;
}

export function detectDownloadTarget(input: {
  userAgent: string;
  platform: string;
  architecture?: string;
}): DownloadTarget {
  const platform = `${input.platform} ${input.userAgent}`;
  if (/Windows|Win32|Win64/i.test(platform)) {
    return 'windows';
  }
  if (/Mac/i.test(platform)) {
    if (input.architecture === 'x86' || input.architecture === 'ia32') {
      return 'mac-intel';
    }
    return 'mac-arm';
  }
  if (/Linux/i.test(platform)) {
    return 'linux-appimage';
  }
  return 'windows';
}
