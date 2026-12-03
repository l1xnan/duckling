import { withBase } from '@rspress/core/runtime';
import { Link } from '@rspress/core/theme';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import './home.css';
import {
  detectDownloadTarget,
  LATEST_RELEASE_API,
  LATEST_RELEASE_URL,
  matchReleaseAssets,
  type DownloadTarget,
  type ReleaseAsset,
} from './downloadTargets';

export type HomeFeature = {
  title: string;
  details: string;
  href: string;
};

export type HomeAction = {
  text: string;
  href: string;
};

export type HomeDownloadOption = {
  id: DownloadTarget;
  label: string;
};

export type HomeDownload = {
  pending: string;
  template: string;
  menuLabel: string;
  options: HomeDownloadOption[];
};

export type HomePageProps = {
  eyebrow: string;
  title: string;
  tagline: string;
  primary: HomeAction;
  download: HomeDownload;
  imageAlt: string;
  sourcesLabel: string;
  sources: string[];
  features: HomeFeature[];
};

function indexLabel(index: number) {
  return String(index + 1).padStart(2, '0');
}

function FeatureIcon({ href }: { href: string }) {
  const icon = FEATURE_ICONS.find((item) => href.includes(item.match));
  if (!icon) return null;
  return icon.node;
}

const stroke = {
  fill: 'none',
  stroke: 'currentColor',
  strokeWidth: 1.75,
  strokeLinecap: 'round' as const,
  strokeLinejoin: 'round' as const,
};

const FEATURE_ICONS: { match: string; node: ReactNode }[] = [
  {
    match: 'data-browsing',
    node: (
      <svg viewBox="0 0 24 24" {...stroke}>
        <rect x="3.5" y="4.5" width="17" height="15" rx="2" />
        <path d="M3.5 9.5h17M3.5 14.5h17M9.5 9.5v10" />
      </svg>
    ),
  },
  {
    match: 'sql-editor',
    node: (
      <svg viewBox="0 0 24 24" {...stroke}>
        <path d="m8 8-4 4 4 4M16 8l4 4-4 4M13 6l-2 12" />
      </svg>
    ),
  },
  {
    match: 'sql-templates',
    node: (
      <svg viewBox="0 0 24 24" {...stroke}>
        <path d="M9 4H8a2 2 0 0 0-2 2v4a2 2 0 0 1-2 2 2 2 0 0 1 2 2v4a2 2 0 0 0 2 2h1" />
        <path d="M15 20h1a2 2 0 0 0 2-2v-4a2 2 0 0 1 2-2 2 2 0 0 1-2-2V6a2 2 0 0 0-2-2h-1" />
      </svg>
    ),
  },
  {
    match: 'analysis',
    node: (
      <svg viewBox="0 0 24 24" {...stroke}>
        <rect x="3.5" y="3.5" width="7" height="7" rx="1.5" />
        <rect x="13.5" y="3.5" width="7" height="7" rx="1.5" />
        <rect x="3.5" y="13.5" width="17" height="7" rx="1.5" />
      </svg>
    ),
  },
  {
    match: 'export',
    node: (
      <svg viewBox="0 0 24 24" {...stroke}>
        <path d="M12 4.5v10" />
        <path d="m8 11 4 4 4-4" />
        <path d="M5 19.5h14" />
      </svg>
    ),
  },
  {
    match: 'data-sources',
    node: (
      <svg viewBox="0 0 24 24" {...stroke}>
        <ellipse cx="12" cy="6" rx="7" ry="2.75" />
        <path d="M5 6v6c0 1.5 3.1 2.75 7 2.75s7-1.25 7-2.75V6" />
        <path d="M5 12v6c0 1.5 3.1 2.75 7 2.75s7-1.25 7-2.75v-6" />
      </svg>
    ),
  },
];

function PlatformIcon({ id }: { id: DownloadTarget }) {
  if (id === 'windows' || id === 'windows-msi') {
    return (
      <svg className="home-os-icon" viewBox="0 0 24 24" aria-hidden="true">
        <path
          fill="currentColor"
          d="M3 5.1 10.2 4v7.3H3zm8.2-1.2L21 2.4v8.9h-9.8zM3 12.7h7.2V20L3 18.9zm8.2.3H21v8.6l-9.8-1.1z"
        />
      </svg>
    );
  }
  if (id === 'mac-arm' || id === 'mac-intel') {
    return (
      <svg className="home-os-icon" viewBox="2.5 1.2 19 21.2" aria-hidden="true">
        <path
          fill="currentColor"
          d="M16.4 12.6c0-2.3 1.9-3.4 2-3.5-1.1-1.6-2.8-1.8-3.4-1.8-1.4-.2-2.8.8-3.5.8s-1.8-.8-3-.8c-1.5 0-3 .9-3.8 2.3-1.6 2.8-.4 7 1.2 9.3.8 1.1 1.7 2.3 2.9 2.3 1.2 0 1.6-.7 3-.7s1.8.7 3 .7 2-1.1 2.7-2.2c.9-1.3 1.2-2.5 1.3-2.6-.1 0-2.5-.9-2.4-3.8zM14.6 6.3c.6-.8 1.1-1.9.9-3-.9.1-2 .6-2.6 1.4-.6.7-1.1 1.8-.9 2.8 1 .1 2-.5 2.6-1.2z"
        />
      </svg>
    );
  }
  return (
    <svg className="home-os-icon" viewBox="5 1 14 22.2" aria-hidden="true">
      <path
        fill="currentColor"
        d="M12 1.6c-2.1.8-3.4 2.8-3 5-1.8.6-3 2.3-3 4.2 0 .9.3 1.7.8 2.4-.7 1.1-.9 2.5-.3 3.7 1 2.3 3.2 3.7 5.5 3.7s4.5-1.4 5.5-3.7c.6-1.2.4-2.6-.3-3.7.5-.7.8-1.5.8-2.4 0-1.9-1.2-3.6-3-4.2.4-2.2-.9-4.2-3-5-.6.4-1.2.7-2 .7s-1.4-.3-2-.7z"
      />
      <ellipse cx="12" cy="14.5" rx="3.6" ry="4.4" className="home-os-icon-cut" />
      <circle cx="10.2" cy="9.2" r="0.9" fill="currentColor" />
      <circle cx="13.8" cy="9.2" r="0.9" fill="currentColor" />
      <path fill="#f76707" d="M10.3 11.1h3.4L12 13z" />
      <ellipse cx="8.2" cy="21.2" rx="2.4" ry="1.15" fill="#f76707" />
      <ellipse cx="15.8" cy="21.2" rx="2.4" ry="1.15" fill="#f76707" />
    </svg>
  );
}

type UserAgentData = {
  platform?: string;
  getHighEntropyValues?: (
    hints: string[],
  ) => Promise<{ architecture?: string }>;
};

function DownloadMenu({ download }: { download: HomeDownload }) {
  const rootRef = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [target, setTarget] = useState<DownloadTarget | null>(null);
  const [hrefs, setHrefs] = useState<Partial<Record<DownloadTarget, string>>>(
    {},
  );

  useEffect(() => {
    let cancelled = false;
    void (async () => {
      const uaData = (
        navigator as Navigator & { userAgentData?: UserAgentData }
      ).userAgentData;
      let architecture: string | undefined;
      try {
        architecture = (await uaData?.getHighEntropyValues?.(['architecture']))
          ?.architecture;
      } catch {
        architecture = undefined;
      }
      if (cancelled) {
        return;
      }
      setTarget(
        detectDownloadTarget({
          userAgent: navigator.userAgent,
          platform: uaData?.platform || navigator.platform,
          architecture,
        }),
      );
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    void fetch(LATEST_RELEASE_API)
      .then(
        (response) => response.json() as Promise<{ assets?: ReleaseAsset[] }>,
      )
      .then((data) => {
        if (!cancelled) {
          setHrefs(matchReleaseAssets(data.assets ?? []));
        }
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    if (!open) {
      return;
    }
    const onPointerDown = (event: PointerEvent) => {
      if (!rootRef.current?.contains(event.target as Node)) {
        setOpen(false);
      }
    };
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        setOpen(false);
      }
    };
    document.addEventListener('pointerdown', onPointerDown);
    document.addEventListener('keydown', onKeyDown);
    return () => {
      document.removeEventListener('pointerdown', onPointerDown);
      document.removeEventListener('keydown', onKeyDown);
    };
  }, [open]);

  const current = download.options.find((option) => option.id === target);
  const label = current
    ? download.template.replace('{name}', current.label)
    : download.pending;
  const href = (target && hrefs[target]) || LATEST_RELEASE_URL;

  return (
    <div className="home-download" ref={rootRef}>
      <a className="home-btn home-btn-primary home-download-main" href={href}>
        {target ? <PlatformIcon id={target} /> : null}
        {label}
      </a>
      <button
        type="button"
        className="home-btn home-btn-primary home-download-caret"
        aria-haspopup="menu"
        aria-expanded={open}
        aria-label={download.menuLabel}
        onClick={() => setOpen((value) => !value)}
      >
        <svg viewBox="0 0 16 16" aria-hidden="true">
          <path
            d="M4 6.5 8 10.5 12 6.5"
            fill="none"
            stroke="currentColor"
            strokeWidth="1.75"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </button>
      {open ? (
        <ul className="home-download-menu" role="menu">
          {download.options.map((option) => (
            <li key={option.id}>
              <a
                role="menuitem"
                href={hrefs[option.id] || LATEST_RELEASE_URL}
                className={option.id === target ? 'is-current' : undefined}
                onClick={() => setOpen(false)}
              >
                <PlatformIcon id={option.id} />
                {option.label}
              </a>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}

export function HomePage({
  eyebrow,
  title,
  tagline,
  primary,
  download,
  imageAlt,
  sourcesLabel,
  sources,
  features,
}: HomePageProps): ReactNode {
  const lightSrc = withBase('/screenshot.png');
  const darkSrc = withBase('/screenshot-dark.png');

  return (
    <main className="home">
      <div className="home-atmosphere" aria-hidden="true">
        <div className="home-orb home-orb-gold" />
        <div className="home-orb home-orb-teal" />
        <div className="home-orb home-orb-apricot" />
        <div className="home-grid" />
      </div>
      <p className="home-eyebrow">
        <span className="home-mark" aria-hidden="true" />
        {eyebrow}
      </p>
      <h1 className="home-title">{title}</h1>
      <p className="home-tagline">{tagline}</p>
      <div className="home-actions">
        <DownloadMenu download={download} />
        <Link className="home-btn home-btn-secondary" href={primary.href}>
          {primary.text}
        </Link>
      </div>

      <div className="home-stage">
        <div className="home-frame">
          <img
            className="home-shot home-shot-light"
            src={lightSrc}
            alt={imageAlt}
          />
          <img
            className="home-shot home-shot-dark"
            src={darkSrc}
            alt={imageAlt}
          />
        </div>
      </div>

      <div className="home-sources">
        <span className="home-sources-label">{sourcesLabel}</span>
        <ul>
          {sources.map((name) => (
            <li key={name}>{name}</li>
          ))}
        </ul>
      </div>

      <div className="home-features">
        {features.map((feature, index) => (
          <Link key={feature.href} className="home-card" href={feature.href}>
            <span className="home-card-head">
              <span className="home-card-icon" aria-hidden="true">
                <FeatureIcon href={feature.href} />
              </span>
              <span className="home-card-index">{indexLabel(index)}</span>
            </span>
            <h2 className="home-card-title">{feature.title}</h2>
            <p className="home-card-details">{feature.details}</p>
          </Link>
        ))}
      </div>
    </main>
  );
}
