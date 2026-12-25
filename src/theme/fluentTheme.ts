import {
  createDarkTheme,
  createLightTheme,
  type BrandVariants,
  type Theme,
} from '@fluentui/react-components';

export type AccentPreset = 'system' | 'teal' | 'cobalt' | 'emerald' | 'plum' | 'slate';
export type ThemeMode = 'system' | 'light' | 'dark';

export const ACCENT_LABELS: Record<AccentPreset, { label: string; swatch: string }> = {
  system: { label: 'Sistema', swatch: '#0e7490' },
  teal: { label: 'Salud (Teal)', swatch: '#0f766e' },
  cobalt: { label: 'Cobalto Windows', swatch: '#0067c0' },
  emerald: { label: 'Clínico (Verde)', swatch: '#15803d' },
  plum: { label: 'Ciruela', swatch: '#7e22ce' },
  slate: { label: 'Grafito', swatch: '#334155' },
};

const BRAND_RAMP_MAP: Record<Exclude<AccentPreset, 'system'>, BrandVariants> = {
  teal: {
    10: '#041f22',
    20: '#093439',
    30: '#0c474d',
    40: '#0e585f',
    50: '#0f6a72',
    60: '#0f766e',
    70: '#168a82',
    80: '#219e96',
    90: '#37b2aa',
    100: '#54c5bd',
    110: '#76d5ce',
    120: '#9be3de',
    130: '#bfefec',
    140: '#daf7f5',
    150: '#ecfcfa',
    160: '#f5fefd',
  },
  cobalt: {
    10: '#001933',
    20: '#002c57',
    30: '#003e78',
    40: '#004e96',
    50: '#005eb3',
    60: '#0067c0',
    70: '#1477d1',
    80: '#2b88de',
    90: '#4999e5',
    100: '#68aaeb',
    110: '#88bcf0',
    120: '#a8cdf4',
    130: '#c7dff8',
    140: '#e0eeff',
    150: '#eff6ff',
    160: '#f7fbff',
  },
  emerald: {
    10: '#052212',
    20: '#0a3a1e',
    30: '#0e4f28',
    40: '#126332',
    50: '#15743c',
    60: '#15803d',
    70: '#1d944a',
    80: '#29a859',
    90: '#42ba6e',
    100: '#61ca86',
    110: '#82d9a0',
    120: '#a4e5ba',
    130: '#c6f0d4',
    140: '#e0f8e8',
    150: '#effcf3',
    160: '#f7fef9',
  },
  plum: {
    10: '#220636',
    20: '#390c59',
    30: '#4e1278',
    40: '#611894',
    50: '#721db0',
    60: '#7e22ce',
    70: '#9036dc',
    80: '#a250e6',
    90: '#b36ced',
    100: '#c389f2',
    110: '#d2a6f6',
    120: '#dfc2f9',
    130: '#ecdcfa',
    140: '#f4ebfc',
    150: '#f9f4fe',
    160: '#fcfaff',
  },
  slate: {
    10: '#0f172a',
    20: '#1e293b',
    30: '#293548',
    40: '#334155',
    50: '#3e4f66',
    60: '#475569',
    70: '#58687d',
    80: '#6b7b91',
    90: '#8190a4',
    100: '#98a6b8',
    110: '#b0bccb',
    120: '#c7d0dc',
    130: '#dce2ea',
    140: '#eaeef4',
    150: '#f3f6f9',
    160: '#f8fafc',
  },
};

function detectSystemAccentBrand(): BrandVariants {
  // En Windows 11/Chromium el acento del sistema puede consultarse con AccentColor
  // y si no está disponible se utiliza el azul-petróleo institucional de salud.
  return {
    10: '#031d26',
    20: '#063140',
    30: '#094356',
    40: '#0c546a',
    50: '#0e647d',
    60: '#0e7490',
    70: '#1687a4',
    80: '#229bb8',
    90: '#39afc9',
    100: '#56c2d9',
    110: '#78d3e6',
    120: '#9de1ef',
    130: '#c1edf6',
    140: '#ddf6fb',
    150: '#eefbfd',
    160: '#f6fdfe',
  };
}

export function buildFluentTheme(mode: 'light' | 'dark', accent: AccentPreset): Theme {
  const brand = accent === 'system' ? detectSystemAccentBrand() : BRAND_RAMP_MAP[accent];
  const base = mode === 'dark' ? createDarkTheme(brand) : createLightTheme(brand);
  return {
    ...base,
    fontFamilyBase:
      '"Segoe UI Variable", "Plus Jakarta Sans", "Segoe UI", system-ui, -apple-system, sans-serif',
    fontFamilyMonospace: '"JetBrains Mono", "Cascadia Mono", Consolas, monospace',
    borderRadiusMedium: '6px',
    borderRadiusLarge: '8px',
  };
}

export function resolveEffectiveMode(mode: ThemeMode): 'light' | 'dark' {
  if (mode === 'light' || mode === 'dark') return mode;
  if (typeof window !== 'undefined' && window.matchMedia) {
    return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  }
  return 'light';
}
