/**
 * Generador mínimo REAL de archivos OOXML (.xlsx) usando almacenamiento ZIP estándar (sin compresión).
 * Se usa únicamente en el modo vista previa del navegador para nunca disfrazar CSV/TSV como .xlsx.
 * En la app de escritorio Windows Tauri, `rust_xlsxwriter` en `crates/rh-core` genera el libro nativo con estilos.
 */
import type { MonthRecord, SchemaColumn, WorkerRecord } from '../api/types';

function crc32(bytes: Uint8Array): number {
  let crc = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) {
    crc ^= bytes[i];
    for (let j = 0; j < 8; j++) {
      const mask = -(crc & 1);
      crc = (crc >>> 1) ^ (0xedb88320 & mask);
    }
  }
  return (crc ^ 0xffffffff) >>> 0;
}

function xmlEscape(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&apos;');
}

function colLetter(index: number): string {
  let n = index;
  let s = '';
  while (n >= 0) {
    s = String.fromCharCode((n % 26) + 65) + s;
    n = Math.floor(n / 26) - 1;
  }
  return s;
}

interface ZipEntry {
  name: string;
  data: Uint8Array;
}

function buildZip(entries: ZipEntry[]): Uint8Array {
  const enc = new TextEncoder();
  const localChunks: Uint8Array[] = [];
  const centralChunks: Uint8Array[] = [];
  let offset = 0;

  for (const entry of entries) {
    const nameBytes = enc.encode(entry.name);
    const data = entry.data;
    const crc = crc32(data);

    const local = new Uint8Array(30 + nameBytes.length);
    const lv = new DataView(local.buffer);
    lv.setUint32(0, 0x04034b50, true);
    lv.setUint16(4, 20, true);
    lv.setUint16(6, 0, true);
    lv.setUint16(8, 0, true); // stored
    lv.setUint16(10, 0, true);
    lv.setUint16(12, 0x21, true);
    lv.setUint32(14, crc, true);
    lv.setUint32(18, data.length, true);
    lv.setUint32(22, data.length, true);
    lv.setUint16(26, nameBytes.length, true);
    lv.setUint16(28, 0, true);
    local.set(nameBytes, 30);

    localChunks.push(local, data);

    const central = new Uint8Array(46 + nameBytes.length);
    const cv = new DataView(central.buffer);
    cv.setUint32(0, 0x02014b50, true);
    cv.setUint16(4, 20, true);
    cv.setUint16(6, 20, true);
    cv.setUint16(8, 0, true);
    cv.setUint16(10, 0, true);
    cv.setUint16(12, 0, true);
    cv.setUint16(14, 0x21, true);
    cv.setUint32(16, crc, true);
    cv.setUint32(20, data.length, true);
    cv.setUint32(24, data.length, true);
    cv.setUint16(28, nameBytes.length, true);
    cv.setUint16(30, 0, true);
    cv.setUint16(32, 0, true);
    cv.setUint16(34, 0, true);
    cv.setUint16(36, 0, true);
    cv.setUint32(38, 0, true);
    cv.setUint32(42, offset, true);
    central.set(nameBytes, 46);
    centralChunks.push(central);

    offset += local.length + data.length;
  }

  const centralSize = centralChunks.reduce((acc, c) => acc + c.length, 0);
  const eocd = new Uint8Array(22);
  const ev = new DataView(eocd.buffer);
  ev.setUint32(0, 0x06054b50, true);
  ev.setUint16(4, 0, true);
  ev.setUint16(6, 0, true);
  ev.setUint16(8, entries.length, true);
  ev.setUint16(10, entries.length, true);
  ev.setUint32(12, centralSize, true);
  ev.setUint32(16, offset, true);
  ev.setUint16(20, 0, true);

  const totalLen = offset + centralSize + eocd.length;
  const out = new Uint8Array(totalLen);
  let cursor = 0;
  for (const c of [...localChunks, ...centralChunks, eocd]) {
    out.set(c, cursor);
    cursor += c.length;
  }
  return out;
}

function buildWorksheetXml(month: MonthRecord, workers: WorkerRecord[], schema: SchemaColumn[]): string {
  const cols = [...schema].filter((c) => c.exportable).sort((a, b) => a.sortOrder - b.sortOrder);
  const totalCols = cols.length + 2;
  const lastCol = colLetter(Math.max(0, totalCols - 1));
  const rowsXml: string[] = [];

  // Fila 1: Título combinado
  rowsXml.push(
    `<row r="1"><c r="A1" t="inlineStr" s="1"><is><t>${xmlEscape(`PLANTILLA Y NÓMINA — ${month.label.toUpperCase()} (${month.period})`)}</t></is></c></row>`
  );

  // Fila 2: Encabezados
  const headerCells = [
    ...cols.map((c, idx) => `<c r="${colLetter(idx)}2" t="inlineStr" s="1"><is><t>${xmlEscape(c.label)}</t></is></c>`),
    `<c r="${colLetter(cols.length)}2" t="inlineStr" s="1"><is><t>Plaza cubierta</t></is></c>`,
    `<c r="${colLetter(cols.length + 1)}2" t="inlineStr" s="1"><is><t>En misión</t></is></c>`,
  ].join('');
  rowsXml.push(`<row r="2">${headerCells}</row>`);

  const merges: string[] = [`<mergeCell ref="A1:${lastCol}1"/>`];
  let r = 3;
  let lastEst = '';
  let areaCount = 0;
  let areaTotal = 0;
  let grandTotal = 0;
  let parity = 0;

  const grouped = [...workers].sort((a, b) => a.estamento.localeCompare(b.estamento) || a.rowOrder - b.rowOrder);

  const pushSubtotal = (area: string, count: number, totalCents: number) => {
    if (!area || count === 0) return;
    const totalColIdx = cols.findIndex((c) => c.key === 'total_calculado');
    const cells = Array.from({ length: totalCols }, (_, idx) => {
      const ref = `${colLetter(idx)}${r}`;
      if (idx === 0) {
        return `<c r="${ref}" t="inlineStr" s="5"><is><t>${xmlEscape(`SUBTOTAL ${area.toUpperCase()} (${count} plazas)`)}</t></is></c>`;
      }
      if (idx === totalColIdx) {
        return `<c r="${ref}" s="6"><v>${(totalCents / 100).toFixed(2)}</v></c>`;
      }
      return `<c r="${ref}" s="5"/>`;
    }).join('');
    rowsXml.push(`<row r="${r}">${cells}</row>`);
    r++;
  };

  for (const w of grouped) {
    if (w.estamento !== lastEst) {
      pushSubtotal(lastEst, areaCount, areaTotal);
      lastEst = w.estamento;
      areaCount = 0;
      areaTotal = 0;
      parity = 0;
      const count = grouped.filter((x) => x.estamento === lastEst).length;
      rowsXml.push(
        `<row r="${r}"><c r="A${r}" t="inlineStr" s="2"><is><t>${xmlEscape(`${lastEst.toUpperCase()} (${count})`)}</t></is></c></row>`
      );
      merges.push(`<mergeCell ref="A${r}:${lastCol}${r}"/>`);
      r++;
    }

    const isVac = !w.plazaOcupada;
    const txtStyle = isVac ? '7' : parity % 2 === 1 ? '4' : '0';
    const moneyStyle = isVac ? '8' : parity % 2 === 1 ? '9' : '3';
    parity++;
    areaCount++;
    areaTotal += w.calculatedTotalCents;
    grandTotal += w.calculatedTotalCents;

    const cells = cols
      .map((c, idx) => {
        const ref = `${colLetter(idx)}${r}`;
        if (c.key === 'id_tarjeta') {
          return w.idTarjeta != null
            ? `<c r="${ref}" s="${txtStyle}"><v>${w.idTarjeta}</v></c>`
            : `<c r="${ref}" s="${txtStyle}"/>`;
        }
        if (c.key === 'nombre') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${xmlEscape(w.nombre)}</t></is></c>`;
        }
        if (c.key === 'categoria') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${xmlEscape(w.categoria)}</t></is></c>`;
        }
        if (c.key === 'grupo') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${xmlEscape(w.grupo)}</t></is></c>`;
        }
        if (c.key === 'ci') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${xmlEscape(w.ci)}</t></is></c>`;
        }
        if (c.key === 'plaza') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${xmlEscape(w.plaza)}</t></is></c>`;
        }
        if (c.key === 'cargo') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${xmlEscape(w.cargo)}</t></is></c>`;
        }
        if (c.key === 'estamento') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${xmlEscape(w.estamento)}</t></is></c>`;
        }
        if (c.key === 'es_cuadro') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${w.esCuadro ? 'Sí' : 'No'}</t></is></c>`;
        }
        if (c.key === 'vinculo') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${xmlEscape(w.vinculo)}</t></is></c>`;
        }
        if (c.key === 'certificado_medico') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${w.certificadoMedico ? 'Sí' : 'No'}</t></is></c>`;
        }
        if (c.key === 'licencia_maternidad') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${w.licenciaMaternidad ? 'Sí' : 'No'}</t></is></c>`;
        }
        if (c.key === 'total_calculado') {
          return `<c r="${ref}" s="${moneyStyle}"><v>${(w.calculatedTotalCents / 100).toFixed(2)}</v></c>`;
        }
        const rawVal = w.fields[c.key];
        if (c.fieldType === 'money') {
          const cents = typeof rawVal === 'number' ? rawVal : 0;
          return `<c r="${ref}" s="${moneyStyle}"><v>${(cents / 100).toFixed(2)}</v></c>`;
        }
        if (c.fieldType === 'boolean' && typeof rawVal === 'boolean') {
          return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${rawVal ? 'Sí' : 'No'}</t></is></c>`;
        }
        return `<c r="${ref}" t="inlineStr" s="${txtStyle}"><is><t>${xmlEscape(String(rawVal ?? ''))}</t></is></c>`;
      })
      .concat([
        `<c r="${colLetter(cols.length)}${r}" t="inlineStr" s="${txtStyle}"><is><t>${w.plazaOcupada ? 'Sí' : 'No'}</t></is></c>`,
        `<c r="${colLetter(cols.length + 1)}${r}" t="inlineStr" s="${txtStyle}"><is><t>${w.enMision ? 'Sí' : 'No'}</t></is></c>`,
      ])
      .join('');
    rowsXml.push(`<row r="${r}">${cells}</row>`);
    r++;
  }

  pushSubtotal(lastEst, areaCount, areaTotal);

  const lastDataRow = Math.max(2, r - 1);
  if (grouped.length > 0) {
    const totalColIdx = cols.findIndex((c) => c.key === 'total_calculado');
    const grandCells = Array.from({ length: totalCols }, (_, idx) => {
      const ref = `${colLetter(idx)}${r}`;
      if (idx === 0) {
        return `<c r="${ref}" t="inlineStr" s="1"><is><t>${xmlEscape(`TOTAL GENERAL (${grouped.length} plazas)`)}</t></is></c>`;
      }
      if (idx === totalColIdx) {
        return `<c r="${ref}" s="10"><v>${(grandTotal / 100).toFixed(2)}</v></c>`;
      }
      return `<c r="${ref}" s="1"/>`;
    }).join('');
    rowsXml.push(`<row r="${r}">${grandCells}</row>`);
  }

  const freezeCols = Math.min(3, cols.length);
  const freezeRef = `${colLetter(freezeCols)}3`;

  return `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <sheetViews><sheetView workbookViewId="0"><pane xSplit="${freezeCols}" ySplit="2" topLeftCell="${freezeRef}" activePane="bottomRight" state="frozen"/></sheetView></sheetViews>
  <sheetData>${rowsXml.join('')}</sheetData>
  <autoFilter ref="A2:${lastCol}${lastDataRow}"/>
  <mergeCells count="${merges.length}">${merges.join('')}</mergeCells>
</worksheet>`;
}

export function downloadRealXlsxWorkbook(
  filename: string,
  sheets: Array<{ month: MonthRecord; workers: WorkerRecord[] }>,
  schema: SchemaColumn[]
): void {
  const enc = new TextEncoder();
  const safeSheets = sheets.length > 0 ? sheets : [
    {
      month: {
        monthId: 'template',
        period: 'AAAA-MM',
        label: 'Plantilla Limpia',
        closed: false,
        sourceNote: '',
        createdAt: '',
        updatedAt: '',
      },
      workers: [],
    },
  ];

  const entries: ZipEntry[] = [];

  const overrides = safeSheets
    .map(
      (_, i) =>
        `<Override PartName="/xl/worksheets/sheet${i + 1}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>`
    )
    .join('');

  entries.push({
    name: '[Content_Types].xml',
    data: enc.encode(
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
  <Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>
  ${overrides}
</Types>`
    ),
  });

  entries.push({
    name: '_rels/.rels',
    data: enc.encode(
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/>
</Relationships>`
    ),
  });

  const sheetDefs = safeSheets
    .map((s, i) => {
      const cleanName = s.month.label.replace(/[\\/?*[\]:]/g, ' ').slice(0, 31);
      return `<sheet name="${xmlEscape(cleanName)}" sheetId="${i + 1}" r:id="rId${i + 1}"/>`;
    })
    .join('');

  entries.push({
    name: 'xl/workbook.xml',
    data: enc.encode(
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships">
  <sheets>${sheetDefs}</sheets>
</workbook>`
    ),
  });

  const sheetRels = safeSheets
    .map(
      (_, i) =>
        `<Relationship Id="rId${i + 1}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet${i + 1}.xml"/>`
    )
    .join('');

  entries.push({
    name: 'xl/_rels/workbook.xml.rels',
    data: enc.encode(
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  ${sheetRels}
  <Relationship Id="rId${safeSheets.length + 1}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/>
</Relationships>`
    ),
  });

  entries.push({
    name: 'xl/styles.xml',
    data: enc.encode(
      `<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
  <fonts count="3">
    <font><sz val="10"/><name val="Segoe UI"/></font>
    <font><b/><sz val="10"/><color rgb="FFFFFFFF"/><name val="Segoe UI"/></font>
    <font><b/><sz val="10"/><color rgb="FF0F4C66"/><name val="Segoe UI"/></font>
  </fonts>
  <fills count="4">
    <fill><patternFill patternType="none"/></fill>
    <fill><patternFill patternType="gray125"/></fill>
    <fill><patternFill patternType="solid"><fgColor rgb="FF0F4C66"/></patternFill></fill>
    <fill><patternFill patternType="solid"><fgColor rgb="FFDCEEF3"/></patternFill></fill>
  </fills>
  <borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>
  <cellXfs count="4">
    <xf numFmtId="0" fontId="0" fillId="0" borderId="0"/>
    <xf numFmtId="0" fontId="1" fillId="2" borderId="0" applyFont="1" applyFill="1"/>
    <xf numFmtId="0" fontId="2" fillId="3" borderId="0" applyFont="1" applyFill="1"/>
    <xf numFmtId="4" fontId="0" fillId="0" borderId="0" applyNumberFormat="1"/>
  </cellXfs>
</styleSheet>`
    ),
  });

  safeSheets.forEach((s, i) => {
    entries.push({
      name: `xl/worksheets/sheet${i + 1}.xml`,
      data: enc.encode(buildWorksheetXml(s.month, s.workers, schema)),
    });
  });

  const zipBytes = buildZip(entries);
  const blob = new Blob([zipBytes.slice()], {
    type: 'application/vnd.openxmlformats-officedocument.spreadsheetml.sheet',
  });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename.endsWith('.xlsx') ? filename : `${filename}.xlsx`;
  document.body.appendChild(a);
  a.click();
  a.remove();
  URL.revokeObjectURL(url);
}
