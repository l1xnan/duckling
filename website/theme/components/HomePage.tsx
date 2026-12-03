import { withBase } from '@rspress/core/runtime';
import { Link } from '@rspress/core/theme';
import type { ReactNode } from 'react';
import './home.css';

export type HomeFeature = {
  title: string;
  details: string;
  href: string;
};

export type HomeAction = {
  text: string;
  href: string;
};

export type HomePageProps = {
  eyebrow: string;
  title: string;
  tagline: string;
  primary: HomeAction;
  secondary: HomeAction;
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

export function HomePage({
  eyebrow,
  title,
  tagline,
  primary,
  secondary,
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
        <Link className="home-btn home-btn-primary" href={primary.href}>
          {primary.text}
        </Link>
        <Link className="home-btn home-btn-secondary" href={secondary.href}>
          {secondary.text}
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
