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

const FALLBACK_SYSTEM_BRAND: BrandVariants = {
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

function rgbToHex(r: number, g: number, b: number): string {
  const clamp = (v: number) => Math.max(0, Math.min(255, Math.round(v)));
  return `#${[clamp(r), clamp(g), clamp(b)]
    .map((v) => v.toString(16).padStart(2, '0'))
    .join('')}`;
}

function mixHex(r: number, g: number, b: number, target: number, factor: number): string {
  return rgbToHex(
    r + (target - r) * factor,
    g + (target - g) * factor,
    b + (target - b) * factor
  );
}

function buildRampFromRgb(r: number, g: number, b: number): BrandVariants {
  return {
    10: mixHex(r, g, b, 0, 0.78),
    20: mixHex(r, g, b, 0, 0.64),
    30: mixHex(r, g, b, 0, 0.48),
    40: mixHex(r, g, b, 0, 0.34),
    50: mixHex(r, g, b, 0, 0.18),
    60: rgbToHex(r, g, b),
    70: mixHex(r, g, b, 255, 0.12),
    80: mixHex(r, g, b, 255, 0.24),
    90: mixHex(r, g, b, 255, 0.36),
    100: mixHex(r, g, b, 255, 0.48),
    110: mixHex(r, g, b, 255, 0.6),
    120: mixHex(r, g, b, 255, 0.72),
    130: mixHex(r, g, b, 255, 0.82),
    140: mixHex(r, g, b, 255, 0.89),
    150: mixHex(r, g, b, 255, 0.94),
    160: mixHex(r, g, b, 255, 0.97),
  };
}

function detectSystemAccentRgbTuple(): [number, number, number] | null {
  if (typeof document === 'undefined' || !document.body) {
    return null;
  }
  try {
    const probe = document.createElement('span');
    probe.style.color = 'AccentColor';
    probe.style.display = 'none';
    document.body.appendChild(probe);
    const computed = window.getComputedStyle(probe).color;
    probe.remove();

    const m = computed.match(/rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)/i);
    if (!m) return null;
    const r = Number(m[1]);
    const g = Number(m[2]);
    const b = Number(m[3]);
    // Ignorar negro/blanco puros si el motor web no expone acento real
    if ((r === 0 && g === 0 && b === 0) || (r === 255 && g === 255 && b === 255)) {
      return null;
    }
    return [r, g, b];
  } catch {
    return null;
  }
}

function detectSystemAccentBrand(): BrandVariants {
  const rgb = detectSystemAccentRgbTuple();
  return rgb ? buildRampFromRgb(rgb[0], rgb[1], rgb[2]) : FALLBACK_SYSTEM_BRAND;
}

export function buildFluentTheme(mode: 'light' | 'dark', accent: AccentPreset): Theme {
  const brand = accent === 'system' ? detectSystemAccentBrand() : BRAND_RAMP_MAP[accent];
  const base = mode === 'dark' ? createDarkTheme(brand) : createLightTheme(brand);
  return {
    ...base,
    fontFamilyBase:
      '"Segoe UI Variable", "Segoe UI", system-ui, -apple-system, sans-serif',
    fontFamilyMonospace: '"Cascadia Mono", Consolas, ui-monospace, monospace',
    borderRadiusMedium: '6px',
    borderRadiusLarge: '8px',
  };
}

export function resolveAccentSwatch(accent: AccentPreset): string {
  if (accent === 'system') {
    const rgb = detectSystemAccentRgbTuple();
    if (rgb) return rgbToHex(rgb[0], rgb[1], rgb[2]);
  }
  return ACCENT_LABELS[accent]?.swatch ?? '#0e7490';
}

export function resolveAccentRgb(accent: AccentPreset): string {
  if (accent === 'system') {
    const rgb = detectSystemAccentRgbTuple();
    if (rgb) return `${rgb[0]}, ${rgb[1]}, ${rgb[2]}`;
  }
  const hex = resolveAccentSwatch(accent).replace('#', '');
  const r = Number.parseInt(hex.slice(0, 2), 16) || 14;
  const g = Number.parseInt(hex.slice(2, 4), 16) || 116;
  const b = Number.parseInt(hex.slice(4, 6), 16) || 144;
  return `${r}, ${g}, ${b}`;
}

export function resolveEffectiveMode(mode: ThemeMode, prefersDark?: boolean): 'light' | 'dark' {
  if (mode === 'light' || mode === 'dark') return mode;
  if (typeof prefersDark === 'boolean') return prefersDark ? 'dark' : 'light';
  if (typeof window !== 'undefined' && window.matchMedia) {
    return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  }
  return 'light';
}
