/**
 * Adaptador unificado de datos:
 * - En app real de escritorio Windows (Tauri 2): delega vía `invoke(...)` en `src-tauri` -> `crates/rh-core` (Rust + SQLite).
 * - En vista previa web de AI Studio: utiliza almacén ficticio en `localStorage`, claramente identificado.
 * Cero SQL en JavaScript.
 */
import { invoke } from '@tauri-apps/api/core';
import {
  buildInitialAuditItems,
  buildInitialWorkersMap,
  computeWorkerTotalCents,
  DEFAULT_CATALOGS,
  DEFAULT_DASHBOARD_WIDGETS,
  DEFAULT_MONTHS,
  DEFAULT_PREVIEW_USERS,
  DEFAULT_SALARY_SCALES,
  DEFAULT_SCHEMA_COLUMNS,
} from './mockData';
import type {
  AuditItem,
  AuditStatus,
  BackupInfo,
  CatalogItem,
  ComparisonEstamentoRow,
  ComparisonMovement,
  ComparisonReport,
  DashboardWidget,
  MonthRecord,
  SalaryScale,
  SchemaColumn,
  UserAccount,
  WorkerRecord,
} from './types';
import { downloadRealXlsxWorkbook } from '../utils/xlsxWriter';
import { formatPeriodLabel, isValidCi11 } from '../utils/format';

export const IS_TAURI_RUNTIME =
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

const STORAGE_KEY = 'rh_salud_preview_state_v1';

interface PreviewDatabase {
  users: UserAccount[];
  months: MonthRecord[];
  workersByMonth: Record<string, WorkerRecord[]>;
  schema: SchemaColumn[];
  catalogs: CatalogItem[];
  scales: SalaryScale[];
  auditItems: AuditItem[];
  dashboardWidgets: DashboardWidget[];
  backups: BackupInfo[];
}

function createFreshPreviewDb(): PreviewDatabase {
  const schema = structuredClone(DEFAULT_SCHEMA_COLUMNS);
  const workersByMonth = buildInitialWorkersMap(schema);
  return {
    users: structuredClone(DEFAULT_PREVIEW_USERS),
    months: structuredClone(DEFAULT_MONTHS),
    workersByMonth,
    schema,
    catalogs: structuredClone(DEFAULT_CATALOGS),
    scales: structuredClone(DEFAULT_SALARY_SCALES),
    auditItems: buildInitialAuditItems(workersByMonth),
    dashboardWidgets: structuredClone(DEFAULT_DASHBOARD_WIDGETS),
    backups: [],
  };
}

function loadPreviewDb(): PreviewDatabase {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      const fresh = createFreshPreviewDb();
      localStorage.setItem(STORAGE_KEY, JSON.stringify(fresh));
      return fresh;
    }
    return JSON.parse(raw) as PreviewDatabase;
  } catch {
    return createFreshPreviewDb();
  }
}

function savePreviewDb(db: PreviewDatabase): void {
  localStorage.setItem(STORAGE_KEY, JSON.stringify(db));
}

function uid(prefix: string): string {
  return `${prefix}-${Math.random().toString(36).slice(2, 10)}`;
}

function createMockBackup(reason: string): BackupInfo {
  const ts = new Date().toISOString().replace(/[:.]/g, '-');
  const hashSeed = `${reason}-${ts}`;
  let h = 2166136261;
  for (let i = 0; i < hashSeed.length; i++) {
    h ^= hashSeed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  const hex = (h >>> 0).toString(16).padStart(8, '0').repeat(8);
  return {
    path: `%LOCALAPPDATA%\\RH Salud Tauri\\backups\\rh_salud_backup_${ts}.sqlite`,
    sha256: hex,
    bytes: 284160,
    integrityOk: true,
    createdAt: new Date().toISOString(),
  };
}

export const dataAdapter = {
  isTauri: IS_TAURI_RUNTIME,

  // --- Sesión / Usuarios ---
  async getUsers(): Promise<UserAccount[]> {
    if (IS_TAURI_RUNTIME) {
      return invoke<UserAccount[]>('cmd_list_users');
    }
    return loadPreviewDb().users;
  },

  async previewLoginByRole(role: 'admin' | 'reader', canExport = true): Promise<UserAccount> {
    const db = loadPreviewDb();
    const match =
      db.users.find((u) => u.role === role && u.canExport === canExport && u.active) ??
      db.users.find((u) => u.role === role && u.active);
    if (!match) {
      throw new Error('No hay usuario ficticio activo para ese rol.');
    }
    return match;
  },

  async saveUser(user: UserAccount): Promise<UserAccount[]> {
    const db = loadPreviewDb();
    const idx = db.users.findIndex((u) => u.id === user.id);
    if (idx >= 0) db.users[idx] = user;
    else db.users.push({ ...user, id: uid('u'), createdAt: new Date().toISOString() });
    savePreviewDb(db);
    return db.users;
  },

  async deleteUser(userId: string): Promise<UserAccount[]> {
    const db = loadPreviewDb();
    db.users = db.users.filter((u) => u.id !== userId);
    savePreviewDb(db);
    return db.users;
  },

  // --- Meses ---
  async listMonths(): Promise<MonthRecord[]> {
    if (IS_TAURI_RUNTIME) {
      return invoke<MonthRecord[]>('cmd_list_months');
    }
    return [...loadPreviewDb().months].sort((a, b) => b.period.localeCompare(a.period));
  },

  async createEmptyMonth(period: string, label?: string): Promise<MonthRecord> {
    if (IS_TAURI_RUNTIME) {
      return invoke<MonthRecord>('cmd_create_month', { period, label: label ?? formatPeriodLabel(period) });
    }
    const db = loadPreviewDb();
    if (db.months.some((m) => m.period === period)) {
      throw new Error(`Ya existe un mes para el periodo ${period}.`);
    }
    const now = new Date().toISOString();
    const record: MonthRecord = {
      monthId: uid('m'),
      period,
      label: label?.trim() || formatPeriodLabel(period),
      closed: false,
      sourceNote: 'Creado vacío manualmente',
      createdAt: now,
      updatedAt: now,
    };
    db.months.push(record);
    db.workersByMonth[record.monthId] = [];
    savePreviewDb(db);
    return record;
  },

  async copyMonth(sourceMonthId: string, targetPeriod: string, targetLabel?: string): Promise<MonthRecord> {
    if (IS_TAURI_RUNTIME) {
      return invoke<MonthRecord>('cmd_copy_month', {
        sourceMonthId,
        targetPeriod,
        targetLabel: targetLabel ?? formatPeriodLabel(targetPeriod),
      });
    }
    const db = loadPreviewDb();
    if (db.months.some((m) => m.period === targetPeriod)) {
      throw new Error(`El periodo ${targetPeriod} ya existe.`);
    }
    const now = new Date().toISOString();
    const newId = uid('m');
    const source = db.months.find((m) => m.monthId === sourceMonthId);
    const record: MonthRecord = {
      monthId: newId,
      period: targetPeriod,
      label: targetLabel?.trim() || formatPeriodLabel(targetPeriod),
      closed: false,
      sourceNote: `Copiado desde ${source?.label ?? sourceMonthId}`,
      createdAt: now,
      updatedAt: now,
    };
    const srcWorkers = db.workersByMonth[sourceMonthId] ?? [];
    db.workersByMonth[newId] = srcWorkers.map((w) => ({
      ...structuredClone(w),
      id: uid('w'),
      monthId: newId,
      excelTotalCents: null,
      updatedAt: now,
    }));
    db.months.push(record);
    savePreviewDb(db);
    return record;
  },

  async toggleMonthClosed(monthId: string): Promise<MonthRecord[]> {
    const db = loadPreviewDb();
    const m = db.months.find((x) => x.monthId === monthId);
    if (m) {
      m.closed = !m.closed;
      m.updatedAt = new Date().toISOString();
    }
    savePreviewDb(db);
    return [...db.months].sort((a, b) => b.period.localeCompare(a.period));
  },

  async deleteMonth(monthId: string): Promise<MonthRecord[]> {
    const db = loadPreviewDb();
    db.backups.unshift(createMockBackup(`delete-month-${monthId}`));
    db.months = db.months.filter((m) => m.monthId !== monthId);
    delete db.workersByMonth[monthId];
    db.auditItems = db.auditItems.filter((a) => a.monthId !== monthId);
    savePreviewDb(db);
    return [...db.months].sort((a, b) => b.period.localeCompare(a.period));
  },

  async clearMonth(monthId: string): Promise<BackupInfo> {
    const db = loadPreviewDb();
    const backup = createMockBackup(`clear-month-${monthId}`);
    db.backups.unshift(backup);
    db.workersByMonth[monthId] = [];
    db.auditItems = db.auditItems.filter((a) => a.monthId !== monthId);
    savePreviewDb(db);
    return backup;
  },

  async resetEntireDatabase(): Promise<BackupInfo> {
    const backup = createMockBackup('full-reset');
    const fresh = createFreshPreviewDb();
    fresh.backups = [backup];
    savePreviewDb(fresh);
    return backup;
  },

  // --- Trabajadores ---
  async listWorkers(monthId: string): Promise<WorkerRecord[]> {
    const db = loadPreviewDb();
    return db.workersByMonth[monthId] ?? [];
  },

  async saveWorker(worker: WorkerRecord): Promise<WorkerRecord> {
    const db = loadPreviewDb();
    const month = db.months.find((m) => m.monthId === worker.monthId);
    if (month?.closed) {
      throw new Error(`El mes "${month.label}" está cerrado y no admite ediciones.`);
    }
    if (!isValidCi11(worker.ci)) {
      throw new Error('El CI debe contener exactamente 11 dígitos.');
    }

    const list = db.workersByMonth[worker.monthId] ?? [];
    const duplicate = list.find((w) => w.ci === worker.ci && w.id !== worker.id);
    if (duplicate) {
      throw new Error(`El CI ${worker.ci} ya existe en este mes (${duplicate.nombre}).`);
    }

    const calculatedTotalCents = computeWorkerTotalCents(worker.fields, db.schema);
    const saved: WorkerRecord = {
      ...worker,
      id: worker.id || uid('w'),
      calculatedTotalCents,
      updatedAt: new Date().toISOString(),
    };

    const idx = list.findIndex((w) => w.id === saved.id);
    if (idx >= 0) {
      list[idx] = saved;
    } else {
      saved.rowOrder = list.length + 1;
      list.push(saved);
    }
    db.workersByMonth[worker.monthId] = list;
    savePreviewDb(db);
    return saved;
  },

  async deleteWorkers(monthId: string, ids: string[]): Promise<void> {
    const db = loadPreviewDb();
    const month = db.months.find((m) => m.monthId === monthId);
    if (month?.closed) {
      throw new Error(`El mes "${month.label}" está cerrado.`);
    }
    const idSet = new Set(ids);
    db.workersByMonth[monthId] = (db.workersByMonth[monthId] ?? []).filter((w) => !idSet.has(w.id));
    db.auditItems = db.auditItems.filter((a) => !a.workerId || !idSet.has(a.workerId));
    savePreviewDb(db);
  },

  // --- Esquema / Catálogos / Escalas ---
  async getSchema(): Promise<SchemaColumn[]> {
    return [...loadPreviewDb().schema].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async saveSchemaColumn(col: SchemaColumn): Promise<SchemaColumn[]> {
    const db = loadPreviewDb();
    const idx = db.schema.findIndex((c) => c.key === col.key);
    if (idx >= 0) db.schema[idx] = col;
    else db.schema.push(col);
    // Recalcular totales de meses abiertos si cambió sumsToTotal
    for (const m of db.months) {
      if (!m.closed) {
        const list = db.workersByMonth[m.monthId] ?? [];
        for (const w of list) {
          w.calculatedTotalCents = computeWorkerTotalCents(w.fields, db.schema);
        }
      }
    }
    savePreviewDb(db);
    return [...db.schema].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async deleteSchemaColumn(key: string): Promise<SchemaColumn[]> {
    const db = loadPreviewDb();
    const target = db.schema.find((c) => c.key === key);
    if (target?.lockedBase) {
      throw new Error('Las columnas base protegidas no pueden eliminarse.');
    }
    db.schema = db.schema.filter((c) => c.key !== key);
    savePreviewDb(db);
    return [...db.schema].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async getCatalogs(): Promise<CatalogItem[]> {
    return loadPreviewDb().catalogs;
  },

  async saveCatalogItem(item: CatalogItem): Promise<CatalogItem[]> {
    const db = loadPreviewDb();
    const idx = db.catalogs.findIndex((c) => c.id === item.id);
    if (idx >= 0) db.catalogs[idx] = item;
    else db.catalogs.push({ ...item, id: uid('cat') });
    savePreviewDb(db);
    return db.catalogs;
  },

  async deleteCatalogItem(id: string): Promise<CatalogItem[]> {
    const db = loadPreviewDb();
    db.catalogs = db.catalogs.filter((c) => c.id !== id);
    savePreviewDb(db);
    return db.catalogs;
  },

  async getSalaryScales(): Promise<SalaryScale[]> {
    return [...loadPreviewDb().scales].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async saveSalaryScale(scale: SalaryScale): Promise<SalaryScale[]> {
    const db = loadPreviewDb();
    const idx = db.scales.findIndex((s) => s.grupo === scale.grupo);
    if (idx >= 0) db.scales[idx] = scale;
    else db.scales.push(scale);
    savePreviewDb(db);
    return [...db.scales].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async recalculateOpenMonthsFromScales(): Promise<number> {
    if (IS_TAURI_RUNTIME) {
      return invoke<number>('cmd_recalculate_open_scales');
    }
    const db = loadPreviewDb();
    const scaleMap = new Map(db.scales.map((s) => [s.grupo, s.salarioEscalaCents]));
    let updated = 0;
    for (const m of db.months) {
      if (m.closed) continue;
      for (const w of db.workersByMonth[m.monthId] ?? []) {
        const nextScale = scaleMap.get(w.grupo);
        if (nextScale !== undefined) {
          w.fields.sal_escala = nextScale;
          w.calculatedTotalCents = computeWorkerTotalCents(w.fields, db.schema);
          updated++;
        }
      }
    }
    savePreviewDb(db);
    return updated;
  },

  // --- Auditoría ---
  async getAuditItems(monthId?: string): Promise<AuditItem[]> {
    const items = loadPreviewDb().auditItems;
    return monthId ? items.filter((a) => a.monthId === monthId) : items;
  },

  async updateAuditStatus(ids: string[], status: AuditStatus): Promise<AuditItem[]> {
    const db = loadPreviewDb();
    const idSet = new Set(ids);
    for (const item of db.auditItems) {
      if (!idSet.has(item.id)) continue;
      item.status = status;
      if (status === 'applied' && item.workerId && item.fieldKey && item.suggestedValue) {
        const list = db.workersByMonth[item.monthId] ?? [];
        const w = list.find((x) => x.id === item.workerId);
        if (w && item.fieldKey === 'grupo') {
          w.grupo = item.suggestedValue;
        } else if (w && item.fieldKey === 'total_calculado') {
          w.excelTotalCents = w.calculatedTotalCents;
        }
      }
    }
    savePreviewDb(db);
    return db.auditItems;
  },

  // --- Dashboard ---
  async getDashboardWidgets(): Promise<DashboardWidget[]> {
    return [...loadPreviewDb().dashboardWidgets].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async saveDashboardWidgets(widgets: DashboardWidget[]): Promise<DashboardWidget[]> {
    const db = loadPreviewDb();
    db.dashboardWidgets = widgets.map((w, idx) => ({ ...w, sortOrder: (idx + 1) * 10 }));
    savePreviewDb(db);
    return db.dashboardWidgets;
  },

  // --- Comparativo ---
  async compareMonths(baseMonthId: string, targetMonthId: string): Promise<ComparisonReport> {
    const db = loadPreviewDb();
    const baseWorkers = db.workersByMonth[baseMonthId] ?? [];
    const targetWorkers = db.workersByMonth[targetMonthId] ?? [];

    const estMap = new Map<string, ComparisonEstamentoRow>();
    const baseByCi = new Map<string, WorkerRecord>();
    const targetByCi = new Map<string, WorkerRecord>();
    let baseTotalCents = 0;
    let targetTotalCents = 0;

    for (const w of baseWorkers) {
      baseTotalCents += w.calculatedTotalCents;
      baseByCi.set(w.ci, w);
      const cur = estMap.get(w.estamento) ?? {
        estamento: w.estamento,
        baseCount: 0,
        targetCount: 0,
        deltaCount: 0,
        baseTotalCents: 0,
        targetTotalCents: 0,
        deltaTotalCents: 0,
      };
      cur.baseCount += 1;
      cur.baseTotalCents += w.calculatedTotalCents;
      estMap.set(w.estamento, cur);
    }

    for (const w of targetWorkers) {
      targetTotalCents += w.calculatedTotalCents;
      targetByCi.set(w.ci, w);
      const cur = estMap.get(w.estamento) ?? {
        estamento: w.estamento,
        baseCount: 0,
        targetCount: 0,
        deltaCount: 0,
        baseTotalCents: 0,
        targetTotalCents: 0,
        deltaTotalCents: 0,
      };
      cur.targetCount += 1;
      cur.targetTotalCents += w.calculatedTotalCents;
      estMap.set(w.estamento, cur);
    }

    const estamentos = Array.from(estMap.values()).map((e) => ({
      ...e,
      deltaCount: e.targetCount - e.baseCount,
      deltaTotalCents: e.targetTotalCents - e.baseTotalCents,
    }));

    const movements: ComparisonMovement[] = [];
    for (const [ci, tw] of targetByCi.entries()) {
      const bw = baseByCi.get(ci);
      if (!bw) {
        movements.push({
          id: `mov-alta-${ci}`,
          ci,
          nombre: tw.nombre,
          estamento: tw.estamento,
          kind: 'alta',
          detail: `Ingreso en ${tw.cargo}`,
          baseTotalCents: 0,
          targetTotalCents: tw.calculatedTotalCents,
          deltaCents: tw.calculatedTotalCents,
        });
      } else if (
        bw.calculatedTotalCents !== tw.calculatedTotalCents ||
        bw.cargo !== tw.cargo ||
        bw.estamento !== tw.estamento
      ) {
        movements.push({
          id: `mov-chg-${ci}`,
          ci,
          nombre: tw.nombre,
          estamento: tw.estamento,
          kind: 'cambio',
          detail: `${bw.cargo} → ${tw.cargo}`,
          baseTotalCents: bw.calculatedTotalCents,
          targetTotalCents: tw.calculatedTotalCents,
          deltaCents: tw.calculatedTotalCents - bw.calculatedTotalCents,
        });
      }
    }

    for (const [ci, bw] of baseByCi.entries()) {
      if (!targetByCi.has(ci)) {
        movements.push({
          id: `mov-baja-${ci}`,
          ci,
          nombre: bw.nombre,
          estamento: bw.estamento,
          kind: 'baja',
          detail: `Baja desde ${bw.cargo}`,
          baseTotalCents: bw.calculatedTotalCents,
          targetTotalCents: 0,
          deltaCents: -bw.calculatedTotalCents,
        });
      }
    }

    return {
      baseMonthId,
      targetMonthId,
      baseCount: baseWorkers.length,
      targetCount: targetWorkers.length,
      baseTotalCents,
      targetTotalCents,
      estamentos,
      movements,
    };
  },

  // --- Exportación real .xlsx ---
  async exportWorkbook(monthIds: string[] | 'template', filename: string): Promise<number> {
    const db = loadPreviewDb();
    if (monthIds === 'template') {
      downloadRealXlsxWorkbook(filename, [], db.schema);
      return 0;
    }
    const sheets = monthIds
      .map((id) => {
        const month = db.months.find((m) => m.monthId === id);
        if (!month) return null;
        return { month, workers: db.workersByMonth[id] ?? [] };
      })
      .filter((x): x is { month: MonthRecord; workers: WorkerRecord[] } => x !== null);
    downloadRealXlsxWorkbook(filename, sheets, db.schema);
    return sheets.reduce((acc, s) => acc + s.workers.length, 0);
  },

  // --- Simulación de importación de hoja en vista previa ---
  async applySimulatedExcelImport(period: string, label: string, workerCount: number): Promise<MonthRecord> {
    const db = loadPreviewDb();
    db.backups.unshift(createMockBackup(`reimport-${period}`));
    const existing = db.months.find((m) => m.period === period);
    const monthId = existing ? existing.monthId : uid('m');
    const now = new Date().toISOString();
    const record: MonthRecord = {
      monthId,
      period,
      label: label || formatPeriodLabel(period),
      closed: false,
      sourceNote: `Importado (vista previa Excel) · ${workerCount} registros`,
      createdAt: existing?.createdAt ?? now,
      updatedAt: now,
    };
    if (!existing) {
      db.months.push(record);
    } else {
      const idx = db.months.findIndex((m) => m.monthId === monthId);
      db.months[idx] = record;
    }
    const sampleSource = db.workersByMonth['m-2025-02'] ?? [];
    db.workersByMonth[monthId] = sampleSource.slice(0, workerCount).map((w, i) => ({
      ...structuredClone(w),
      id: uid('imp'),
      monthId,
      rowOrder: i + 1,
      updatedAt: now,
    }));
    savePreviewDb(db);
    return record;
  },

  async listBackups(): Promise<BackupInfo[]> {
    return loadPreviewDb().backups;
  },

  async createVerifiedBackupNow(): Promise<BackupInfo> {
    const db = loadPreviewDb();
    const backup = createMockBackup('manual');
    db.backups.unshift(backup);
    savePreviewDb(db);
    return backup;
  },
};
