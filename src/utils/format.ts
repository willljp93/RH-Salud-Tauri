/**
 * Utilidades estrictas de dinero en centavos enteros (i64 conceptualmente) y CI de 11 dígitos.
 * Regla cubana/española: `4.500` = cuatro mil quinientos (450.000 centavos), NUNCA 4,50.
 * Los formatos regionales de enteros y fechas respetan `Intl` del sistema operativo.
 */

function resolveLocale(): string {
  if (typeof navigator !== 'undefined' && navigator.language) {
    return navigator.language;
  }
  return 'es-CU';
}

export function parseCubanMoneyToCents(raw: string): { ok: true; cents: number } | { ok: false; error: string } {
  const cleaned = raw
    .trim()
    .replace(/CUP/gi, '')
    .replace(/\$/g, '')
    .replace(/\u00a0/g, '')
    .replace(/\s+/g, '');

  if (!cleaned || cleaned === '-') {
    return { ok: false, error: `Importe vacío o inválido: "${raw}"` };
  }

  let negative = false;
  let body = cleaned;
  if (body.startsWith('-')) {
    negative = true;
    body = body.slice(1);
  } else if (body.startsWith('+')) {
    body = body.slice(1);
  }

  if (!body || !/^[0-9.,]+$/.test(body)) {
    return { ok: false, error: `Caracteres inválidos en importe: "${raw}"` };
  }

  const hasDot = body.includes('.');
  const hasComma = body.includes(',');
  let intPart = '';
  let decPart = '';

  if (hasDot && hasComma) {
    const lastComma = body.lastIndexOf(',');
    const lastDot = body.lastIndexOf('.');
    if (lastComma > lastDot) {
      intPart = body.slice(0, lastComma).replace(/\./g, '');
      decPart = body.slice(lastComma + 1);
    } else {
      intPart = body.slice(0, lastDot).replace(/,/g, '');
      decPart = body.slice(lastDot + 1);
    }
  } else if (hasDot) {
    const parts = body.split('.');
    const isThousands = parts.length > 1 && parts.slice(1).every((p) => p.length === 3) && parts[0].length > 0;
    if (isThousands) {
      intPart = parts.join('');
    } else if (parts.length === 2 && parts[1].length <= 2) {
      intPart = parts[0];
      decPart = parts[1];
    } else {
      return { ok: false, error: `Formato de puntos ambiguo: "${raw}"` };
    }
  } else if (hasComma) {
    const parts = body.split(',');
    if (parts.length === 2 && parts[1].length <= 2) {
      intPart = parts[0];
      decPart = parts[1];
    } else {
      return { ok: false, error: `Formato de coma inválido: "${raw}"` };
    }
  } else {
    intPart = body;
  }

  if (!/^\d+$/.test(intPart) || (decPart && !/^\d{1,2}$/.test(decPart))) {
    return { ok: false, error: `Número monetario inválido: "${raw}"` };
  }

  const units = Number.parseInt(intPart, 10);
  const centsVal =
    decPart.length === 0
      ? 0
      : decPart.length === 1
        ? Number.parseInt(decPart, 10) * 10
        : Number.parseInt(decPart, 10);
  if (!Number.isSafeInteger(units * 100 + centsVal)) {
    return { ok: false, error: 'Importe fuera de rango seguro.' };
  }
  const total = units * 100 + centsVal;
  return { ok: true, cents: negative ? -total : total };
}

export function formatCubanCents(cents: number, withCurrency = false): string {
  const safe = Math.round(cents || 0);
  const negative = safe < 0;
  const abs = Math.abs(safe);
  const units = Math.floor(abs / 100);
  const rem = abs % 100;
  const uFormatted = units.toString().replace(/\B(?=(\d{3})+(?!\d))/g, '.');
  const remFormatted = rem.toString().padStart(2, '0');
  const base = `${negative ? '-' : ''}${uFormatted},${remFormatted}`;
  return withCurrency ? `${base} CUP` : base;
}

export function formatCubanCentsCompact(cents: number): string {
  const safe = Math.round(cents || 0);
  const abs = Math.abs(safe);
  if (abs >= 100_000_000) {
    return `${(safe / 100_000_000).toFixed(2).replace('.', ',')} M CUP`;
  }
  return formatCubanCents(safe, true);
}

export function formatIntegerLocale(val: number): string {
  try {
    return new Intl.NumberFormat(resolveLocale(), { maximumFractionDigits: 0 }).format(Math.round(val));
  } catch {
    return Math.round(val).toString().replace(/\B(?=(\d{3})+(?!\d))/g, '.');
  }
}

export function formatDateTimeLocale(isoString: string): string {
  const dt = new Date(isoString);
  if (Number.isNaN(dt.getTime())) return isoString;
  try {
    return new Intl.DateTimeFormat(resolveLocale(), {
      dateStyle: 'medium',
      timeStyle: 'short',
    }).format(dt);
  } catch {
    return isoString;
  }
}

export function normalizeCi11(raw: string): string {
  return raw.replace(/[\s-]/g, '').trim();
}

export function isValidCi11(raw: string): boolean {
  return /^\d{11}$/.test(normalizeCi11(raw));
}

export function formatPeriodLabel(period: string): string {
  const [y, m] = period.split('-');
  const monthIdx = Number.parseInt(m ?? '0', 10);
  const yearNum = Number.parseInt(y ?? '0', 10);
  if (monthIdx >= 1 && monthIdx <= 12 && yearNum > 0) {
    try {
      const date = new Date(Date.UTC(yearNum, monthIdx - 1, 15));
      const monthName = new Intl.DateTimeFormat(resolveLocale(), {
        month: 'long',
        timeZone: 'UTC',
      }).format(date);
      const cap = monthName.charAt(0).toUpperCase() + monthName.slice(1);
      return `${cap} ${yearNum}`;
    } catch {
      // Fallback below
    }
  }
  const names = [
    '',
    'Enero',
    'Febrero',
    'Marzo',
    'Abril',
    'Mayo',
    'Junio',
    'Julio',
    'Agosto',
    'Septiembre',
    'Octubre',
    'Noviembre',
    'Diciembre',
  ];
  return names[monthIdx] ? `${names[monthIdx]} ${y}` : period;
}
