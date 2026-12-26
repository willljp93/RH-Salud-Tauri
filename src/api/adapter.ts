/**
 * Adaptador unificado de datos:
 * - En aplicación de escritorio Windows (Tauri 2): delega 100% vía IPC (`invoke`) en `src-tauri` -> `crates/rh-core` (Rust + SQLite),
 *   sin fallbacks silenciosos ni `localStorage`.
 * - En vista previa web (navegador): utiliza almacén ficticio en `localStorage` exclusivamente para demostración visual.
 */
import { invoke } from '@tauri-apps/api/core';
import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog';
import {
  buildInitialAuditItems,
  buildInitialWorkersMap,
  computeWorkerTotalCents,
  DEFAULT_APPROVED_POSITIONS,
  DEFAULT_CATALOGS,
  DEFAULT_DASHBOARD_WIDGETS,
  DEFAULT_MONTHS,
  DEFAULT_PREVIEW_USERS,
  DEFAULT_SALARY_SCALES,
  DEFAULT_SCHEMA_COLUMNS,
  DEFAULT_SYSTEM_UI_SETTINGS,
} from './mockData';
import type {
  AdminUserSaveInput,
  AdminUserSaveResult,
  ApprovedPosition,
  ApprovedPositionSummaryRow,
  ApprovedPositionsOverview,
  AuditBatchOutcome,
  AuditBatchResult,
  AuditItem,
  AuditStatus,
  AuthAuditEntry,
  BackupInfo,
  BootstrapResult,
  CatalogItem,
  ComparisonEstamentoRow,
  ComparisonMovement,
  ComparisonReport,
  DashboardChartData,
  DashboardFilter,
  DashboardSummaryResponse,
  DashboardWidget,
  ExcelSheetAnalysis,
  ExportScope,
  GroupSummary,
  ImportExecutionOptions,
  ImportSheetMapping,
  ImportSheetPreview,
  ImportSummary,
  LoginUserProfile,
  MonthRecord,
  PasswordResetResult,
  RestoreBackupResult,
  SalaryScale,
  SchemaColumn,
  SessionInfo,
  SystemUiSettings,
  UserAccount,
  WorkerPageResult,
  WorkerQuery,
  WorkerRecord,
} from './types';
import { downloadRealXlsxWorkbook } from '../utils/xlsxWriter';
import { formatPeriodLabel, isValidCi11 } from '../utils/format';
import { useAppStore } from '../store/useAppStore';

export const IS_TAURI_RUNTIME =
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

const STORAGE_KEY = 'rh_salud_preview_state_v3';

interface PreviewDatabase {
  users: UserAccount[];
  months: MonthRecord[];
  workersByMonth: Record<string, WorkerRecord[]>;
  schema: SchemaColumn[];
  catalogs: CatalogItem[];
  scales: SalaryScale[];
  approvedPositions: ApprovedPosition[];
  systemUiSettings: SystemUiSettings;
  auditItems: AuditItem[];
  dashboardWidgets: DashboardWidget[];
  backups: BackupInfo[];
}

interface TauriErrorShape {
  code?: string;
  message?: string;
}

function parseTauriError(err: unknown): Error {
  if (err && typeof err === 'object') {
    const shaped = err as TauriErrorShape;
    if (typeof shaped.message === 'string' && shaped.message.trim()) {
      const error = new Error(shaped.message);
      (error as Error & { code?: string }).code = shaped.code;
      return error;
    }
  }
  if (typeof err === 'string' && err.trim()) {
    try {
      const parsed = JSON.parse(err) as TauriErrorShape;
      if (parsed.message) {
        const error = new Error(parsed.message);
        (error as Error & { code?: string }).code = parsed.code;
        return error;
      }
    } catch {
      return new Error(err);
    }
  }
  if (err instanceof Error) return err;
  return new Error('Error inesperado al comunicarse con el núcleo Rust.');
}

async function tauriInvoke<T>(
  cmd: string,
  args: Record<string, unknown> = {},
  includeToken = true
): Promise<T> {
  const token = useAppStore.getState().sessionToken;
  const payload = includeToken ? { ...args, token } : args;
  try {
    return await invoke<T>(cmd, payload);
  } catch (rawErr) {
    const parsed = parseTauriError(rawErr);
    const code = (parsed as Error & { code?: string }).code;
    if (includeToken && token && code === 'UNAUTHORIZED') {
      useAppStore.getState().setSession(null);
    }
    throw parsed;
  }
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
    approvedPositions: structuredClone(DEFAULT_APPROVED_POSITIONS),
    systemUiSettings: structuredClone(DEFAULT_SYSTEM_UI_SETTINGS),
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
    const parsed = JSON.parse(raw) as Partial<PreviewDatabase>;
    return {
      ...createFreshPreviewDb(),
      ...parsed,
    };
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
    id: uid('bkp'),
    path: `%LOCALAPPDATA%\\RH Salud Tauri\\backups\\rh_salud_backup_${ts}.sqlite`,
    sha256: hex,
    bytes: 284160,
    integrityOk: true,
    verifiedTables: 'months:3, workers:404',
    createdAt: new Date().toISOString(),
  };
}

function computePreviewMetric(widget: DashboardWidget, workers: WorkerRecord[]): number {
  const scoped =
    widget.filterKey && widget.filterValue !== undefined && widget.filterValue !== ''
      ? workers.filter((w) => {
          const fk = widget.filterKey!;
          if (fk === 'estamento') return w.estamento === widget.filterValue;
          if (fk === 'vinculo') return w.vinculo === widget.filterValue;
          if (fk === 'grupo') return w.grupo === widget.filterValue;
          if (fk === 'categoria') return w.categoria === widget.filterValue;
          if (fk === 'cargo') return w.cargo === widget.filterValue;
          if (fk === 'plaza') return w.plaza === widget.filterValue;
          if (fk === 'plazaOcupada') return String(w.plazaOcupada) === widget.filterValue;
          if (fk === 'esCuadro') return String(w.esCuadro) === widget.filterValue;
          return String(w.fields[fk] ?? '') === widget.filterValue;
        })
      : workers;

  if (widget.metric === 'count') return scoped.filter((w) => w.plazaOcupada).length;
  if (widget.metric === 'vacantes') return scoped.filter((w) => !w.plazaOcupada).length;
  if (widget.metric === 'pluriempleo') {
    return scoped.filter((w) => w.plazaOcupada && w.vinculo === 'Pluriempleo').length;
  }
  if (widget.metric === 'mision') {
    return scoped.filter((w) => w.plazaOcupada && (w.enMision || w.vinculo === 'Misión')).length;
  }

  const getVal = (w: WorkerRecord) =>
    widget.columnKey === 'total_calculado'
      ? w.calculatedTotalCents
      : typeof w.fields[widget.columnKey] === 'number'
        ? (w.fields[widget.columnKey] as number)
        : 0;

  if (widget.metric === 'sum') return scoped.reduce((acc, w) => acc + getVal(w), 0);
  if (widget.metric === 'avg') {
    const occupied = scoped.filter((w) => w.plazaOcupada);
    return occupied.length === 0
      ? 0
      : Math.round(occupied.reduce((acc, w) => acc + getVal(w), 0) / occupied.length);
  }
  return 0;
}

function previewWorkerMatches(w: WorkerRecord, filter?: DashboardFilter | WorkerQuery): boolean {
  if (!filter) return true;
  if ('includeVacantes' in filter && filter.includeVacantes === false && !w.plazaOcupada) {
    return false;
  }
  if ('soloCuadros' in filter && filter.soloCuadros && !w.esCuadro) {
    return false;
  }
  if (filter.plazaOcupada !== undefined && w.plazaOcupada !== filter.plazaOcupada) return false;
  if (filter.estamentos && filter.estamentos.length > 0 && !filter.estamentos.includes(w.estamento)) return false;
  if (filter.vinculos && filter.vinculos.length > 0 && !filter.vinculos.includes(w.vinculo)) return false;
  if (filter.grupos && filter.grupos.length > 0 && !filter.grupos.includes(w.grupo)) return false;
  if (filter.cargos && filter.cargos.length > 0 && !filter.cargos.includes(w.cargo)) return false;
  if (filter.plazas && filter.plazas.length > 0 && !filter.plazas.includes(w.plaza)) return false;
  const q = (filter.search ?? '').trim().toLowerCase();
  if (q) {
    const base = `${w.idTarjeta ?? ''} ${w.nombre} ${w.ci} ${w.plaza} ${w.cargo} ${w.estamento} ${w.grupo} ${w.vinculo} ${w.categoria}`.toLowerCase();
    if (base.includes(q)) return true;
    return Object.values(w.fields).some((val) => {
      if (val === null || val === undefined) return false;
      if (typeof val === 'boolean') return (val ? 'si sí true' : 'no false').includes(q);
      return String(val).toLowerCase().includes(q);
    });
  }
  return true;
}

function previewGroupKeyForWorker(w: WorkerRecord, groupBy: string): string {
  if (groupBy === 'estamento_con_cuadros') {
    return w.esCuadro ? 'Cuadros' : w.estamento?.trim() || 'Sin clasificar';
  }
  const rawKey =
    groupBy === 'categoria'
      ? w.categoria
      : groupBy === 'grupo'
        ? w.grupo
        : groupBy === 'cargo'
          ? w.cargo
          : groupBy === 'vinculo'
            ? w.vinculo
            : groupBy === 'plaza'
              ? w.plaza
              : w.estamento;
  return rawKey && rawKey.trim() ? rawKey : 'Sin clasificar';
}

function computePreviewGroupSummaries(workers: WorkerRecord[], groupBy: string): GroupSummary[] {
  if (groupBy === 'none') return [];
  const map = new Map<string, GroupSummary>();
  for (const w of workers) {
    const key = previewGroupKeyForWorker(w, groupBy);
    const cur = map.get(key) ?? {
      groupKey: key,
      label: key,
      count: 0,
      occupiedCount: 0,
      vacantCount: 0,
      misionCount: 0,
      pluriempleoCount: 0,
      cuadroCount: 0,
      totalCents: 0,
    };
    cur.count += 1;
    if (w.plazaOcupada) cur.occupiedCount += 1;
    else cur.vacantCount += 1;
    if (w.enMision || w.vinculo === 'Misión') cur.misionCount += 1;
    if (w.vinculo === 'Pluriempleo') cur.pluriempleoCount += 1;
    if (w.esCuadro) cur.cuadroCount = (cur.cuadroCount ?? 0) + 1;
    cur.totalCents += w.calculatedTotalCents;
    map.set(key, cur);
  }
  return Array.from(map.values()).sort((a, b) => {
    if (groupBy === 'estamento_con_cuadros') {
      if (a.groupKey === 'Cuadros') return -1;
      if (b.groupKey === 'Cuadros') return 1;
    }
    return a.label.localeCompare(b.label, 'es');
  });
}

export const dataAdapter = {
  isTauri: IS_TAURI_RUNTIME,

  // --- Autenticación, Perfiles y Ajustes Visuales ---
  async checkFirstRun(): Promise<boolean> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<boolean>('check_first_run', {}, false);
    }
    return false;
  },

  async listLoginProfiles(): Promise<LoginUserProfile[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<LoginUserProfile[]>('cmd_list_login_profiles', {}, false);
    }
    return loadPreviewDb()
      .users.filter((u) => u.active)
      .map((u) => ({
        id: u.id,
        username: u.username,
        displayName: u.displayName,
        role: u.role,
        avatarData: u.avatarData ?? null,
      }));
  },

  async updateOwnAvatar(avatarData: string | null): Promise<UserAccount> {
    if (IS_TAURI_RUNTIME) {
      const updated = await tauriInvoke<UserAccount>('cmd_update_own_avatar', { avatarData });
      useAppStore.getState().setSessionUser(updated);
      return updated;
    }
    const current = useAppStore.getState().sessionUser;
    if (!current) throw new Error('Debe iniciar sesión primero.');
    const db = loadPreviewDb();
    const target = db.users.find((u) => u.id === current.id);
    const updatedUser: UserAccount = { ...current, avatarData };
    if (target) {
      target.avatarData = avatarData;
      savePreviewDb(db);
    }
    useAppStore.getState().setSessionUser(updatedUser);
    return updatedUser;
  },

  async getSystemUiSettings(): Promise<SystemUiSettings> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<SystemUiSettings>('cmd_get_system_ui_settings', {}, false);
    }
    return loadPreviewDb().systemUiSettings;
  },

  async saveSystemUiSettings(settings: SystemUiSettings): Promise<SystemUiSettings> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<SystemUiSettings>('cmd_save_system_ui_settings', { settings });
    }
    const db = loadPreviewDb();
    db.systemUiSettings = settings;
    savePreviewDb(db);
    return settings;
  },

  async bootstrapAdmin(
    username: string,
    displayName: string,
    password: string
  ): Promise<BootstrapResult> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<BootstrapResult>(
        'cmd_bootstrap_admin',
        { username, displayName, password },
        false
      );
    }
    throw new Error('La creación inicial de administrador solo aplica en el entorno de escritorio SQLite.');
  },

  async login(username: string, password: string): Promise<SessionInfo> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<SessionInfo>('cmd_login', { username, password }, false);
    }
    throw new Error(
      'En la vista previa web no se validan contraseñas reales. Seleccione una tarjeta o use el acceso de vista previa.'
    );
  },

  async validateSession(): Promise<UserAccount> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<UserAccount>('cmd_validate_session');
    }
    const user = useAppStore.getState().sessionUser;
    if (!user) throw new Error('Sin sesión activa.');
    return user;
  },

  async logout(): Promise<void> {
    if (IS_TAURI_RUNTIME) {
      try {
        await tauriInvoke<void>('cmd_logout');
      } finally {
        useAppStore.getState().setSession(null);
      }
      return;
    }
    useAppStore.getState().setSession(null);
  },

  async changePassword(currentPassword: string, newPassword: string): Promise<PasswordResetResult> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<PasswordResetResult>('cmd_change_password', {
        currentPassword,
        newPassword,
      });
    }
    throw new Error('El cambio real de contraseña requiere almacenamiento SQLite + Argon2id en Tauri.');
  },

  async recoverPassword(
    username: string,
    recoveryCode: string,
    newPassword: string
  ): Promise<PasswordResetResult> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<PasswordResetResult>(
        'cmd_recover_password',
        { username, recoveryCode, newPassword },
        false
      );
    }
    throw new Error('La recuperación por código de un solo uso requiere SQLite local en Tauri.');
  },

  async getUsers(): Promise<UserAccount[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<UserAccount[]>('cmd_list_users');
    }
    return loadPreviewDb().users;
  },

  async previewLoginByRole(role: 'admin' | 'reader', canExport = true): Promise<UserAccount> {
    if (IS_TAURI_RUNTIME) {
      throw new Error('El acceso de vista previa está deshabilitado en escritorio.');
    }
    const db = loadPreviewDb();
    const match =
      db.users.find((u) => u.role === role && u.canExport === canExport && u.active) ??
      db.users.find((u) => u.role === role && u.active);
    if (!match) {
      throw new Error('No hay usuario ficticio activo para ese rol.');
    }
    return match;
  },

  async previewLoginByUsername(username: string): Promise<UserAccount> {
    if (IS_TAURI_RUNTIME) {
      throw new Error('El acceso de vista previa está deshabilitado en escritorio.');
    }
    const db = loadPreviewDb();
    const match = db.users.find((u) => u.username === username && u.active);
    if (!match) {
      throw new Error('Perfil ficticio no encontrado.');
    }
    return match;
  },

  async saveUser(input: AdminUserSaveInput): Promise<AdminUserSaveResult> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<AdminUserSaveResult>('cmd_save_user', { input });
    }
    const db = loadPreviewDb();
    const idx = input.id ? db.users.findIndex((u) => u.id === input.id) : -1;
    const prevAvatar = idx >= 0 ? db.users[idx].avatarData ?? null : null;
    const saved: UserAccount = {
      id: idx >= 0 ? db.users[idx].id : uid('u'),
      username: input.username.trim(),
      displayName: input.displayName.trim(),
      role: input.role,
      canExport: input.role === 'admin' ? true : input.canExport,
      mustChangePassword: idx >= 0 ? db.users[idx].mustChangePassword : true,
      active: input.active,
      createdAt: idx >= 0 ? db.users[idx].createdAt : new Date().toISOString(),
      avatarData: input.avatarData !== undefined ? input.avatarData : prevAvatar,
    };
    if (idx >= 0) db.users[idx] = saved;
    else db.users.push(saved);
    savePreviewDb(db);
    return {
      users: db.users,
      recoveryCode: idx < 0 ? 'REC-VISTA-PREVIA' : null,
      temporaryPassword: idx < 0 ? input.initialPassword || 'Preview#2026' : null,
    };
  },

  async adminResetUserPassword(
    userId: string,
    customTempPassword?: string | null
  ): Promise<AdminUserSaveResult> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<AdminUserSaveResult>('cmd_admin_reset_user_password', {
        userId,
        customTempPassword: customTempPassword?.trim() || null,
      });
    }
    const db = loadPreviewDb();
    const target = db.users.find((u) => u.id === userId);
    if (target) target.mustChangePassword = true;
    savePreviewDb(db);
    return {
      users: db.users,
      temporaryPassword: customTempPassword?.trim() || 'Temp#Preview99',
      recoveryCode: 'REC-PREVIEW-NUEVO',
    };
  },

  async deleteUser(userId: string): Promise<UserAccount[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<UserAccount[]>('cmd_delete_user', { userId });
    }
    const db = loadPreviewDb();
    db.users = db.users.filter((u) => u.id !== userId);
    savePreviewDb(db);
    return db.users;
  },

  async listAuthAudit(limit = 50): Promise<AuthAuditEntry[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<AuthAuditEntry[]>('cmd_list_auth_audit', { limit });
    }
    return [];
  },

  // --- Meses ---
  async listMonths(): Promise<MonthRecord[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<MonthRecord[]>('cmd_list_months');
    }
    return [...loadPreviewDb().months].sort((a, b) => b.period.localeCompare(a.period));
  },

  async createEmptyMonth(period: string, label?: string): Promise<MonthRecord> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<MonthRecord>('cmd_create_month', {
        period,
        label: label ?? formatPeriodLabel(period),
      });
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
      return tauriInvoke<MonthRecord>('cmd_copy_month', {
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
    const sameYear = source && source.period.slice(0, 4) === targetPeriod.slice(0, 4);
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
    let cardSeq = 1;
    db.workersByMonth[newId] = srcWorkers.map((w) => ({
      ...structuredClone(w),
      id: uid('w'),
      monthId: newId,
      idTarjeta: !w.plazaOcupada ? null : sameYear ? w.idTarjeta ?? cardSeq++ : cardSeq++,
      excelTotalCents: null,
      updatedAt: now,
    }));
    db.months.push(record);
    savePreviewDb(db);
    return record;
  },

  async setMonthClosed(monthId: string, closed: boolean): Promise<MonthRecord[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<MonthRecord[]>('cmd_set_month_closed', { monthId, closed });
    }
    const db = loadPreviewDb();
    const m = db.months.find((x) => x.monthId === monthId);
    if (m) {
      m.closed = closed;
      m.updatedAt = new Date().toISOString();
    }
    savePreviewDb(db);
    return [...db.months].sort((a, b) => b.period.localeCompare(a.period));
  },

  async deleteMonth(monthId: string, typedConfirmation: string): Promise<BackupInfo> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<BackupInfo>('cmd_delete_month', {
        monthId,
        typedConfirmation,
      });
    }
    if (typedConfirmation.trim() !== 'ELIMINAR MES') {
      throw new Error('Debe escribir exactamente: ELIMINAR MES');
    }
    const db = loadPreviewDb();
    const target = db.months.find((m) => m.monthId === monthId);
    if (!target) throw new Error('Mes no encontrado.');
    if (target.closed) {
      throw new Error(`El mes "${target.label}" está cerrado. Reábralo antes de eliminarlo.`);
    }
    const backup = createMockBackup(`delete-month-${monthId}`);
    db.backups.unshift(backup);
    db.months = db.months.filter((m) => m.monthId !== monthId);
    delete db.workersByMonth[monthId];
    db.auditItems = db.auditItems.filter((a) => a.monthId !== monthId);
    savePreviewDb(db);
    return backup;
  },

  async clearMonth(monthId: string, typedConfirmation: string): Promise<BackupInfo> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<BackupInfo>('cmd_clear_month', { monthId, typedConfirmation });
    }
    if (typedConfirmation.trim() !== 'VACIAR MES') {
      throw new Error('Debe escribir exactamente: VACIAR MES');
    }
    const db = loadPreviewDb();
    const backup = createMockBackup(`clear-month-${monthId}`);
    db.backups.unshift(backup);
    db.workersByMonth[monthId] = [];
    db.auditItems = db.auditItems.filter((a) => a.monthId !== monthId);
    savePreviewDb(db);
    return backup;
  },

  async resetEntireDatabase(typedConfirmation: string): Promise<BackupInfo> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<BackupInfo>('cmd_danger_reset_database', { typedConfirmation });
    }
    if (typedConfirmation.trim() !== 'RESTABLECER BASE') {
      throw new Error('Debe escribir exactamente: RESTABLECER BASE');
    }
    const backup = createMockBackup('full-reset');
    const fresh = createFreshPreviewDb();
    fresh.backups = [backup];
    savePreviewDb(fresh);
    return backup;
  },

  // --- Trabajadores ---
  async listWorkersPage(query: WorkerQuery): Promise<WorkerPageResult> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<WorkerPageResult>('cmd_list_workers', { query });
    }
    const db = loadPreviewDb();
    const all = db.workersByMonth[query.monthId] ?? [];
    const filtered = all.filter((w) => previewWorkerMatches(w, query));
    if (query.sortBy) {
      const dir = query.sortDir === 'desc' ? -1 : 1;
      const key = query.sortBy;
      filtered.sort((a, b) => {
        let cmp = 0;
        if (key === 'id_tarjeta') {
          cmp = (a.idTarjeta ?? Number.MAX_SAFE_INTEGER) - (b.idTarjeta ?? Number.MAX_SAFE_INTEGER);
        } else if (key === 'total_calculado' || key === 'calculatedTotalCents') {
          cmp = a.calculatedTotalCents - b.calculatedTotalCents;
        } else if (key === 'nombre') {
          cmp = (a.plazaOcupada ? a.nombre : 'Vacante').localeCompare(
            b.plazaOcupada ? b.nombre : 'Vacante',
            'es'
          );
        } else if (
          key === 'categoria' ||
          key === 'grupo' ||
          key === 'ci' ||
          key === 'plaza' ||
          key === 'cargo' ||
          key === 'estamento' ||
          key === 'vinculo'
        ) {
          cmp = String(a[key]).localeCompare(String(b[key]), 'es');
        } else {
          const av = a.fields[key];
          const bv = b.fields[key];
          if (typeof av === 'number' || typeof bv === 'number') {
            cmp = (typeof av === 'number' ? av : 0) - (typeof bv === 'number' ? bv : 0);
          } else {
            cmp = String(av ?? '').localeCompare(String(bv ?? ''), 'es');
          }
        }
        return cmp !== 0 ? cmp * dir : a.rowOrder - b.rowOrder;
      });
    }
    const grandTotalCents = filtered.reduce((acc, w) => acc + w.calculatedTotalCents, 0);
    const groupSummaries = computePreviewGroupSummaries(filtered, query.groupBy ?? 'estamento');
    const page = Math.max(1, query.page ?? 1);
    const pageSize = Math.max(1, query.pageSize ?? 500);
    const start = (page - 1) * pageSize;
    return {
      items: filtered.slice(start, start + pageSize),
      filteredIds: filtered.map((w) => w.id),
      totalCount: all.length,
      filteredCount: filtered.length,
      grandTotalCents,
      groupSummaries,
      page,
      pageSize,
    };
  },

  async listWorkers(monthId: string): Promise<WorkerRecord[]> {
    const res = await this.listWorkersPage({ monthId, page: 1, pageSize: 5000 });
    return res.items;
  },

  async saveWorker(worker: WorkerRecord): Promise<WorkerRecord> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<WorkerRecord>('cmd_save_worker', { worker });
    }
    const db = loadPreviewDb();
    const month = db.months.find((m) => m.monthId === worker.monthId);
    if (!month) {
      throw new Error('Mes destino no encontrado.');
    }
    if (month.closed) {
      throw new Error(`El mes "${month.label}" está cerrado y no admite ediciones.`);
    }
    if (worker.id) {
      for (const [mId, list] of Object.entries(db.workersByMonth)) {
        if (mId !== worker.monthId && list.some((w) => w.id === worker.id)) {
          throw new Error('El ID del registro pertenece a otro mes.');
        }
      }
    }
    const cleanCi = worker.plazaOcupada ? worker.ci.trim() : '';
    if (cleanCi && !isValidCi11(cleanCi)) {
      throw new Error('El CI debe contener exactamente 11 dígitos o dejarse vacío si está pendiente.');
    }
    if (worker.estamento.trim().toLowerCase() === 'cuadros') {
      throw new Error('«Cuadro» ya no es un Área; seleccione un Área real y marque «Es Cuadro».');
    }

    const cleanPlaza = (worker.plaza || (worker.vinculo === 'Pluriempleo' ? 'Pluriempleo' : 'Plantilla')).trim();
    const list = db.workersByMonth[worker.monthId] ?? [];
    if (cleanCi) {
      const duplicate = list.find(
        (w) =>
          w.ci === cleanCi &&
          w.plaza.trim().toLowerCase() === cleanPlaza.toLowerCase() &&
          w.id !== worker.id
      );
      if (duplicate) {
        throw new Error(
          `Ya existe el CI ${cleanCi} en la plaza "${cleanPlaza}" (${duplicate.nombre}). Para pluriempleo indique una plaza distinta.`
        );
      }
    }

    let nextCardId = worker.idTarjeta ?? null;
    if (!worker.plazaOcupada) {
      nextCardId = null;
    } else if (nextCardId != null) {
      const cidDup = list.find((w) => w.idTarjeta === nextCardId && w.id !== worker.id);
      if (cidDup) {
        throw new Error(`El ID de tarjeta #${nextCardId} ya está asignado a ${cidDup.nombre}.`);
      }
    } else {
      const maxCid = list.reduce((acc, w) => Math.max(acc, w.idTarjeta ?? 0), 0);
      nextCardId = maxCid + 1;
    }

    const calculatedTotalCents = computeWorkerTotalCents(worker.fields, db.schema);
    const saved: WorkerRecord = {
      ...worker,
      ci: cleanCi,
      idTarjeta: nextCardId,
      nombre: worker.plazaOcupada ? worker.nombre.trim() : worker.nombre.trim() || 'Vacante',
      plaza: cleanPlaza,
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

  async deleteWorkers(monthId: string, ids: string[]): Promise<number> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<number>('cmd_delete_workers', { monthId, ids });
    }
    const db = loadPreviewDb();
    const month = db.months.find((m) => m.monthId === monthId);
    if (month?.closed) {
      throw new Error(`El mes "${month.label}" está cerrado.`);
    }
    const idSet = new Set(ids);
    const prev = db.workersByMonth[monthId] ?? [];
    db.workersByMonth[monthId] = prev.filter((w) => !idSet.has(w.id));
    db.auditItems = db.auditItems.filter((a) => !a.workerId || !idSet.has(a.workerId));
    savePreviewDb(db);
    return prev.length - db.workersByMonth[monthId].length;
  },

  async resequenceCardIds(year: number): Promise<number> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<number>('cmd_resequence_card_ids', { year });
    }
    const db = loadPreviewDb();
    const reservedIds = new Set<number>();
    const assigned = new Map<string, number>();

    const closedYearMonths = db.months
      .filter((m) => m.closed && m.period.startsWith(`${year}-`))
      .sort((a, b) => a.period.localeCompare(b.period));
    for (const m of closedYearMonths) {
      for (const w of db.workersByMonth[m.monthId] ?? []) {
        if (w.plazaOcupada && w.idTarjeta != null && w.idTarjeta > 0) {
          reservedIds.add(w.idTarjeta);
          if (w.ci.trim()) {
            const key = `${w.ci.trim()}::${w.plaza.trim().toLowerCase()}`;
            if (!assigned.has(key)) assigned.set(key, w.idTarjeta);
          }
        }
      }
    }

    const openYearMonths = db.months
      .filter((m) => !m.closed && m.period.startsWith(`${year}-`))
      .sort((a, b) => a.period.localeCompare(b.period));
    let seq = 1;
    let updated = 0;
    for (const m of openYearMonths) {
      for (const w of db.workersByMonth[m.monthId] ?? []) {
        if (!w.plazaOcupada) {
          w.idTarjeta = null;
          continue;
        }
        const key = w.ci.trim() ? `${w.ci.trim()}::${w.plaza.trim().toLowerCase()}` : w.id;
        let cid = assigned.get(key);
        if (!cid) {
          while (reservedIds.has(seq)) seq++;
          cid = seq++;
          reservedIds.add(cid);
          assigned.set(key, cid);
        }
        w.idTarjeta = cid;
        updated++;
      }
    }
    savePreviewDb(db);
    return updated;
  },

  // --- Plazas aprobadas por Área y Cargo (vigencia anual) ---
  async listApprovedPositions(year: number): Promise<ApprovedPosition[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<ApprovedPosition[]>('cmd_list_approved_positions', { year });
    }
    return loadPreviewDb().approvedPositions.filter((a) => a.year === year);
  },

  async saveApprovedPosition(item: ApprovedPosition): Promise<ApprovedPosition[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<ApprovedPosition[]>('cmd_save_approved_position', { item });
    }
    const db = loadPreviewDb();
    const clean: ApprovedPosition = {
      ...item,
      id: item.id || uid('apr'),
      areaLabel: item.areaLabel.trim(),
      cargoLabel: item.cargoLabel.trim(),
      note: item.note.trim(),
      updatedAt: new Date().toISOString(),
    };
    const idx = db.approvedPositions.findIndex(
      (x) =>
        x.id === clean.id ||
        (x.year === clean.year &&
          x.areaLabel === clean.areaLabel &&
          x.cargoLabel === clean.cargoLabel)
    );
    if (idx >= 0) db.approvedPositions[idx] = clean;
    else db.approvedPositions.push(clean);
    savePreviewDb(db);
    return db.approvedPositions.filter((a) => a.year === clean.year);
  },

  async deleteApprovedPosition(id: string, year: number): Promise<ApprovedPosition[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<ApprovedPosition[]>('cmd_delete_approved_position', { id, year });
    }
    const db = loadPreviewDb();
    db.approvedPositions = db.approvedPositions.filter((a) => a.id !== id);
    savePreviewDb(db);
    return db.approvedPositions.filter((a) => a.year === year);
  },

  async getApprovedPositionsOverview(year: number, monthId?: string | null): Promise<ApprovedPositionsOverview> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<ApprovedPositionsOverview>('cmd_get_approved_positions_overview', {
        year,
        monthId: monthId || null,
      });
    }
    const db = loadPreviewDb();
    const resolvedMonth =
      monthId ||
      [...db.months]
        .filter((m) => m.period.startsWith(`${year}-`))
        .sort((a, b) => b.period.localeCompare(a.period))[0]?.monthId ||
      null;
    const workers = resolvedMonth ? db.workersByMonth[resolvedMonth] ?? [] : [];
    const approved = db.approvedPositions.filter((a) => a.year === year);

    const counts = new Map<string, { area: string; cargo: string; occ: number; vac: number }>();
    for (const w of workers) {
      const k = `${w.estamento}::${w.cargo}`;
      const cur = counts.get(k) ?? { area: w.estamento, cargo: w.cargo, occ: 0, vac: 0 };
      if (w.plazaOcupada) cur.occ++;
      else cur.vac++;
      counts.set(k, cur);
    }

    const consumed = new Set<string>();
    const rows: ApprovedPositionSummaryRow[] = [];

    for (const ap of approved.filter((a) => a.cargoLabel.trim() !== '')) {
      const k = `${ap.areaLabel}::${ap.cargoLabel}`;
      consumed.add(k);
      const match = counts.get(k);
      const occ = match?.occ ?? 0;
      const vac = match?.vac ?? 0;
      rows.push({
        id: ap.id,
        year,
        areaLabel: ap.areaLabel,
        cargoLabel: ap.cargoLabel,
        approvedCount: ap.approvedCount,
        occupiedCount: occ,
        vacantCount: vac,
        missingCount: ap.approvedCount - occ,
        registeredGap: ap.approvedCount - (occ + vac),
        note: ap.note,
      });
    }

    for (const ap of approved.filter((a) => a.cargoLabel.trim() === '')) {
      let occ = 0;
      let vac = 0;
      for (const [k, v] of counts.entries()) {
        if (consumed.has(k)) continue;
        if (v.area.toLowerCase() === ap.areaLabel.toLowerCase()) {
          occ += v.occ;
          vac += v.vac;
          consumed.add(k);
        }
      }
      rows.push({
        id: ap.id,
        year,
        areaLabel: ap.areaLabel,
        cargoLabel: ap.cargoLabel,
        approvedCount: ap.approvedCount,
        occupiedCount: occ,
        vacantCount: vac,
        missingCount: ap.approvedCount - occ,
        registeredGap: ap.approvedCount - (occ + vac),
        note: ap.note,
      });
    }

    for (const [k, v] of counts.entries()) {
      if (consumed.has(k)) continue;
      rows.push({
        id: null,
        year,
        areaLabel: v.area,
        cargoLabel: v.cargo,
        approvedCount: 0,
        occupiedCount: v.occ,
        vacantCount: v.vac,
        missingCount: -v.occ,
        registeredGap: -(v.occ + v.vac),
        note: 'Sin cuota aprobada definida',
      });
    }

    rows.sort((a, b) => a.areaLabel.localeCompare(b.areaLabel, 'es') || a.cargoLabel.localeCompare(b.cargoLabel, 'es'));
    const totalApproved = rows.reduce((s, r) => s + r.approvedCount, 0);
    const totalOccupied = rows.reduce((s, r) => s + r.occupiedCount, 0);
    const totalVacantRegistered = rows.reduce((s, r) => s + r.vacantCount, 0);
    return {
      year,
      monthId: resolvedMonth,
      totalApproved,
      totalOccupied,
      totalVacantRegistered,
      totalMissing: totalApproved - totalOccupied,
      rows,
    };
  },

  // --- Esquema / Catálogos / Escalas ---
  async getSchema(): Promise<SchemaColumn[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<SchemaColumn[]>('cmd_get_schema');
    }
    return [...loadPreviewDb().schema].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async saveSchemaColumn(col: SchemaColumn): Promise<SchemaColumn[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<SchemaColumn[]>('cmd_save_schema_column', { col });
    }
    const db = loadPreviewDb();
    const idx = db.schema.findIndex((c) => c.key === col.key);
    if (idx >= 0) db.schema[idx] = col;
    else db.schema.push(col);
    for (const m of db.months) {
      if (!m.closed) {
        for (const w of db.workersByMonth[m.monthId] ?? []) {
          w.calculatedTotalCents = computeWorkerTotalCents(w.fields, db.schema);
        }
      }
    }
    savePreviewDb(db);
    return [...db.schema].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async deleteSchemaColumn(key: string): Promise<SchemaColumn[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<SchemaColumn[]>('cmd_delete_schema_column', { key });
    }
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
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<CatalogItem[]>('cmd_get_catalogs');
    }
    return loadPreviewDb().catalogs;
  },

  async saveCatalogItem(item: CatalogItem): Promise<CatalogItem[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<CatalogItem[]>('cmd_save_catalog_item', { item });
    }
    const db = loadPreviewDb();
    if (item.catalogKey === 'estamentos' && item.label.trim().toLowerCase() === 'cuadros') {
      throw new Error('«Cuadros» ya no es un Área; se registra con el indicador Sí/No en cada trabajador.');
    }
    const idx = db.catalogs.findIndex((c) => c.id === item.id);
    if (idx >= 0) {
      const prev = db.catalogs[idx];
      const nextLabel = item.label.trim();
      const nextCode = item.code.trim();
      const labelChanged = prev.label !== nextLabel;
      const codeChanged = prev.code !== nextCode;
      if (labelChanged || codeChanged) {
        const colField =
          prev.catalogKey === 'estamentos'
            ? 'estamento'
            : prev.catalogKey === 'categorias'
              ? 'categoria'
              : prev.catalogKey === 'grupos'
                ? 'grupo'
                : prev.catalogKey === 'vinculos'
                  ? 'vinculo'
                  : 'cargo';
        const usedClosed = db.months
          .filter((m) => m.closed)
          .some((m) =>
            (db.workersByMonth[m.monthId] ?? []).some(
              (w) => w[colField] === prev.label || (prev.code && w[colField] === prev.code)
            )
          );
        if (usedClosed) {
          throw new Error(
            `No se puede renombrar '${prev.label}' porque existen meses cerrados que referencian este valor.`
          );
        }
        for (const m of db.months.filter((m) => !m.closed)) {
          for (const w of db.workersByMonth[m.monthId] ?? []) {
            if (prev.catalogKey === 'categorias' && w.categoria === prev.code && codeChanged) {
              w.categoria = nextCode;
            } else if (w[colField] === prev.label && labelChanged) {
              (w[colField] as string) = nextLabel;
            }
          }
        }
        if (labelChanged && prev.catalogKey === 'estamentos') {
          for (const ap of db.approvedPositions) {
            if (ap.areaLabel === prev.label) ap.areaLabel = nextLabel;
          }
        } else if (labelChanged && prev.catalogKey === 'cargos') {
          for (const ap of db.approvedPositions) {
            if (ap.cargoLabel === prev.label) ap.cargoLabel = nextLabel;
          }
        }
      }
      db.catalogs[idx] = { ...item, code: nextCode, label: nextLabel };
    } else {
      db.catalogs.push({ ...item, id: uid('cat'), code: item.code.trim(), label: item.label.trim() });
    }
    savePreviewDb(db);
    return db.catalogs;
  },

  async deleteCatalogItem(id: string): Promise<CatalogItem[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<CatalogItem[]>('cmd_delete_catalog_item', { id });
    }
    const db = loadPreviewDb();
    const target = db.catalogs.find((c) => c.id === id);
    if (target) {
      const colField =
        target.catalogKey === 'estamentos'
          ? 'estamento'
          : target.catalogKey === 'categorias'
            ? 'categoria'
            : target.catalogKey === 'grupos'
              ? 'grupo'
              : target.catalogKey === 'vinculos'
                ? 'vinculo'
                : 'cargo';
      const usedCount = Object.values(db.workersByMonth)
        .flat()
        .filter((w) => w[colField] === target.label || (target.code && w[colField] === target.code)).length;
      const aprCount =
        target.catalogKey === 'estamentos'
          ? db.approvedPositions.filter((a) => a.areaLabel === target.label).length
          : target.catalogKey === 'cargos'
            ? db.approvedPositions.filter((a) => a.cargoLabel === target.label).length
            : 0;
      if (usedCount + aprCount > 0) {
        throw new Error(
          `No se puede eliminar '${target.label}' porque está en uso por ${usedCount} registro(s) y ${aprCount} cuota(s) aprobada(s). Desactívelo en lugar de eliminarlo.`
        );
      }
    }
    db.catalogs = db.catalogs.filter((c) => c.id !== id);
    savePreviewDb(db);
    return db.catalogs;
  },

  async getSalaryScales(): Promise<SalaryScale[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<SalaryScale[]>('cmd_get_salary_scales');
    }
    return [...loadPreviewDb().scales].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async saveSalaryScale(scale: SalaryScale): Promise<SalaryScale[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<SalaryScale[]>('cmd_save_salary_scale', { scale });
    }
    const db = loadPreviewDb();
    const idx = db.scales.findIndex((s) => s.grupo === scale.grupo);
    if (idx >= 0) db.scales[idx] = scale;
    else db.scales.push(scale);
    savePreviewDb(db);
    return [...db.scales].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async recalculateOpenMonthsFromScales(): Promise<number> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<number>('cmd_recalculate_open_scales');
    }
    const db = loadPreviewDb();
    const scaleMap = new Map(db.scales.map((s) => [s.grupo, s]));
    let updated = 0;
    for (const m of db.months) {
      if (m.closed) continue;
      for (const w of db.workersByMonth[m.monthId] ?? []) {
        const sc = scaleMap.get(w.grupo);
        if (sc !== undefined) {
          if (sc.effectiveFrom && m.period < sc.effectiveFrom) continue;
          w.fields.sal_escala = sc.salarioEscalaCents;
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
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<AuditItem[]>('cmd_get_audit_items', { monthId: monthId || null });
    }
    const items = loadPreviewDb().auditItems;
    return monthId ? items.filter((a) => a.monthId === monthId) : items;
  },

  async updateAuditStatus(ids: string[], status: AuditStatus): Promise<AuditBatchResult> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<AuditBatchResult>('cmd_update_audit_status', { ids, status });
    }
    const db = loadPreviewDb();
    const outcomes: AuditBatchOutcome[] = [];
    let appliedCount = 0;
    let ignoredCount = 0;
    let reopenedCount = 0;
    let notAppliedCount = 0;
    let errorCount = 0;

    for (const id of ids) {
      const item = db.auditItems.find((a) => a.id === id);
      if (!item) {
        errorCount++;
        outcomes.push({ id, status: 'error', reason: 'Hallazgo no encontrado.' });
        continue;
      }
      const month = db.months.find((m) => m.monthId === item.monthId);
      if (month?.closed) {
        notAppliedCount++;
        outcomes.push({ id, status: 'not_applied', reason: 'El mes está cerrado.' });
        continue;
      }
      if (status === 'open') {
        item.status = 'open';
        reopenedCount++;
        outcomes.push({ id, status: 'reopened', reason: 'Reabierto para revisión.' });
        continue;
      }
      if (status === 'ignored') {
        item.status = 'ignored';
        ignoredCount++;
        outcomes.push({ id, status: 'ignored', reason: 'Marcado como ignorado.' });
        continue;
      }
      if (item.status === 'applied' || item.status === 'ignored') {
        notAppliedCount++;
        outcomes.push({
          id,
          status: 'not_applied',
          reason: `Ya está '${item.status}'; reábralo antes de volver a aplicar.`,
        });
        continue;
      }
      const list = db.workersByMonth[item.monthId] ?? [];
      const w = item.workerId ? list.find((x) => x.id === item.workerId) : undefined;
      if (!w) {
        notAppliedCount++;
        outcomes.push({ id, status: 'not_applied', reason: 'No se encontró trabajador vinculado.' });
        continue;
      }
      if (item.fieldKey === 'grupo' && item.suggestedValue && item.suggestedValue.trim()) {
        w.grupo = item.suggestedValue.trim();
        item.status = 'applied';
        appliedCount++;
        outcomes.push({ id, status: 'applied', reason: 'Grupo actualizado.' });
      } else if (item.fieldKey === 'total_calculado') {
        w.excelTotalCents = w.calculatedTotalCents;
        item.status = 'applied';
        appliedCount++;
        outcomes.push({ id, status: 'applied', reason: 'Total conciliado con el cálculo.' });
      } else {
        notAppliedCount++;
        outcomes.push({
          id,
          status: 'not_applied',
          reason: `Tipo '${item.kind}' requiere corrección manual en el formulario.`,
        });
      }
    }
    savePreviewDb(db);
    return {
      items: db.auditItems,
      appliedCount,
      ignoredCount,
      reopenedCount,
      notAppliedCount,
      errorCount,
      outcomes,
    };
  },

  // --- Dashboard ---
  async getDashboardWidgets(): Promise<DashboardWidget[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<DashboardWidget[]>('cmd_get_dashboard_widgets');
    }
    return [...loadPreviewDb().dashboardWidgets].sort((a, b) => a.sortOrder - b.sortOrder);
  },

  async saveDashboardWidgets(widgets: DashboardWidget[]): Promise<DashboardWidget[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<DashboardWidget[]>('cmd_save_dashboard_widgets', { widgets });
    }
    const db = loadPreviewDb();
    db.dashboardWidgets = widgets.map((w, idx) => ({ ...w, sortOrder: (idx + 1) * 10 }));
    savePreviewDb(db);
    return db.dashboardWidgets;
  },

  async getDashboardSummary(
    monthId: string,
    filter?: DashboardFilter
  ): Promise<DashboardSummaryResponse> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<DashboardSummaryResponse>('cmd_get_dashboard_summary', {
        monthId,
        filter: filter ?? null,
      });
    }
    const db = loadPreviewDb();
    const allWorkers = db.workersByMonth[monthId] ?? [];
    const workers = allWorkers.filter((w) => previewWorkerMatches(w, filter));
    const widgets = [...db.dashboardWidgets].sort((a, b) => a.sortOrder - b.sortOrder);
    const kpis = widgets
      .filter((w) => w.kind === 'kpi')
      .map((w) => ({ widgetId: w.id, value: computePreviewMetric(w, workers) }));
    const charts: DashboardChartData[] = widgets
      .filter((w) => w.kind === 'chart')
      .map((w) => {
        const groupKey = w.groupBy ?? 'estamento';
        const buckets = new Map<string, WorkerRecord[]>();
        for (const worker of workers) {
          const k =
            groupKey === 'estamento_con_cuadros'
              ? worker.esCuadro
                ? 'Cuadros'
                : worker.estamento || 'Sin clasificar'
              : String(worker[groupKey] || 'Sin clasificar');
          const arr = buckets.get(k) ?? [];
          arr.push(worker);
          buckets.set(k, arr);
        }
        const isMoney = w.metric === 'sum' || w.metric === 'avg';
        return {
          widgetId: w.id,
          points: Array.from(buckets.entries()).map(([label, items]) => {
            const raw = computePreviewMetric(w, items);
            return {
              label,
              value: isMoney ? Number((raw / 100).toFixed(2)) : raw,
              rawValue: raw,
            };
          }),
        };
      });
    return {
      monthId,
      totalWorkerCount: allWorkers.length,
      workerCount: workers.length,
      kpis,
      charts,
    };
  },

  // --- Comparativo ---
  async compareMonths(baseMonthId: string, targetMonthId: string): Promise<ComparisonReport> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<ComparisonReport>('cmd_compare_months', {
        baseMonthId,
        targetMonthId,
      });
    }
    const db = loadPreviewDb();
    const baseWorkers = db.workersByMonth[baseMonthId] ?? [];
    const targetWorkers = db.workersByMonth[targetMonthId] ?? [];

    const estMap = new Map<string, ComparisonEstamentoRow>();
    const baseByKey = new Map<string, WorkerRecord>();
    const targetByKey = new Map<string, WorkerRecord>();
    let baseTotalCents = 0;
    let targetTotalCents = 0;
    let baseOccupied = 0;
    let targetOccupied = 0;

    for (const w of baseWorkers) {
      baseTotalCents += w.calculatedTotalCents;
      if (w.plazaOcupada) {
        baseOccupied++;
        if (w.ci.trim()) baseByKey.set(`${w.ci}::${w.plaza}`, w);
      }
      const cur = estMap.get(w.estamento) ?? {
        estamento: w.estamento,
        baseCount: 0,
        targetCount: 0,
        deltaCount: 0,
        baseTotalCents: 0,
        targetTotalCents: 0,
        deltaTotalCents: 0,
      };
      if (w.plazaOcupada) cur.baseCount += 1;
      cur.baseTotalCents += w.calculatedTotalCents;
      estMap.set(w.estamento, cur);
    }

    for (const w of targetWorkers) {
      targetTotalCents += w.calculatedTotalCents;
      if (w.plazaOcupada) {
        targetOccupied++;
        if (w.ci.trim()) targetByKey.set(`${w.ci}::${w.plaza}`, w);
      }
      const cur = estMap.get(w.estamento) ?? {
        estamento: w.estamento,
        baseCount: 0,
        targetCount: 0,
        deltaCount: 0,
        baseTotalCents: 0,
        targetTotalCents: 0,
        deltaTotalCents: 0,
      };
      if (w.plazaOcupada) cur.targetCount += 1;
      cur.targetTotalCents += w.calculatedTotalCents;
      estMap.set(w.estamento, cur);
    }

    const estamentos = Array.from(estMap.values()).map((e) => ({
      ...e,
      deltaCount: e.targetCount - e.baseCount,
      deltaTotalCents: e.targetTotalCents - e.baseTotalCents,
    }));

    const movements: ComparisonMovement[] = [];
    for (const [slotKey, tw] of targetByKey.entries()) {
      const bw = baseByKey.get(slotKey);
      if (!bw) {
        movements.push({
          id: `mov-alta-${slotKey}`,
          ci: tw.ci,
          plaza: tw.plaza,
          nombre: tw.nombre,
          estamento: tw.estamento,
          kind: 'alta',
          detail: `Ingreso en ${tw.cargo} (${tw.plaza})`,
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
          id: `mov-chg-${slotKey}`,
          ci: tw.ci,
          plaza: tw.plaza,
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

    for (const [slotKey, bw] of baseByKey.entries()) {
      if (!targetByKey.has(slotKey)) {
        movements.push({
          id: `mov-baja-${slotKey}`,
          ci: bw.ci,
          plaza: bw.plaza,
          nombre: bw.nombre,
          estamento: bw.estamento,
          kind: 'baja',
          detail: `Baja desde ${bw.cargo} (${bw.plaza})`,
          baseTotalCents: bw.calculatedTotalCents,
          targetTotalCents: 0,
          deltaCents: -bw.calculatedTotalCents,
        });
      }
    }

    return {
      baseMonthId,
      targetMonthId,
      baseCount: baseOccupied,
      targetCount: targetOccupied,
      baseTotalCents,
      targetTotalCents,
      estamentos,
      movements,
    };
  },

  // --- Excel real y Asistente 5 pasos ---
  async pickAndAnalyzeExcel(
    targetPeriodsBySheet?: Record<string, string>
  ): Promise<{ filePath: string; analyses: ExcelSheetAnalysis[] } | null> {
    if (!IS_TAURI_RUNTIME) {
      return null;
    }
    const chosen = await openDialog({
      multiple: false,
      directory: false,
      filters: [{ name: 'Libros de Excel', extensions: ['xlsx', 'xlsm', 'xls'] }],
    });
    if (!chosen || typeof chosen !== 'string') {
      return null;
    }
    const analyses = await tauriInvoke<ExcelSheetAnalysis[]>('cmd_analyze_excel', {
      filePath: chosen,
      overridesBySheet: null,
      targetPeriodsBySheet: targetPeriodsBySheet ?? null,
    });
    return { filePath: chosen, analyses };
  },

  async analyzeExcel(
    filePath: string,
    overridesBySheet?: Record<string, Record<string, string>>,
    targetPeriodsBySheet?: Record<string, string>
  ): Promise<ExcelSheetAnalysis[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<ExcelSheetAnalysis[]>('cmd_analyze_excel', {
        filePath,
        overridesBySheet: overridesBySheet ?? null,
        targetPeriodsBySheet: targetPeriodsBySheet ?? null,
      });
    }
    return (await this.buildPreviewMockAnalysis(overridesBySheet, targetPeriodsBySheet)).analyses;
  },

  async buildPreviewMockAnalysis(
    _overridesBySheet?: Record<string, Record<string, string>>,
    targetPeriodsBySheet?: Record<string, string>
  ): Promise<{ filePath: string; analyses: ExcelSheetAnalysis[] }> {
    const db = loadPreviewDb();
    const feb = db.workersByMonth['m-2025-02'] ?? [];
    const totalCalc = feb.reduce((s, w) => s + w.calculatedTotalCents, 0);
    const chosenPeriod = targetPeriodsBySheet?.['FEBRERO 2025'] ?? '2025-02';
    const existing = db.months.find((m) => m.period === chosenPeriod);
    return {
      filePath: 'C:\\Plantillas\\FEBRERO_2025_DEMO.xlsx',
      analyses: [
        {
          sheetName: 'FEBRERO 2025',
          fileSha256: 'preview-sha256-ficticio',
          detectedPeriod: '2025-02',
          estimatedWorkers: feb.length,
          vacantCount: feb.filter((w) => !w.plazaOcupada).length,
          cuadrosCount: feb.filter((w) => w.esCuadro).length,
          legacyCuadroRows: 0,
          separatorsSkipped: 11,
          detectedSeparators: ['MÉDICOS (24)', 'ESTOMATÓLOGOS (8)', 'ENFERMERÍA SUPERIOR (18)', 'PLURIEMPLEO'],
          detectedColumns: [
            { index: 0, letter: 'A', headerText: 'Nombre y apellidos', mappedKey: 'nombre', inferredType: 'text' },
            { index: 1, letter: 'B', headerText: 'Cat.', mappedKey: 'categoria', inferredType: 'catalog' },
            { index: 2, letter: 'C', headerText: 'Grupo', mappedKey: 'grupo', inferredType: 'catalog' },
            { index: 3, letter: 'D', headerText: 'CI', mappedKey: 'ci', inferredType: 'ci11' },
            { index: 4, letter: 'E', headerText: 'Cargo actual', mappedKey: 'cargo', inferredType: 'catalog' },
            { index: 5, letter: 'F', headerText: 'Sal. Escala', mappedKey: 'sal_escala', inferredType: 'money' },
            { index: 14, letter: 'O', headerText: 'SIUM', mappedKey: 'sium', inferredType: 'money' },
            { index: 25, letter: 'Z', headerText: 'Total a cobrar', mappedKey: 'total_calculado', inferredType: 'calculated' },
          ],
          totalCalculatedCents: totalCalc,
          totalExcelCents: totalCalc,
          reconciliationDiffCents: 0,
          auditWarnings: 3,
          rowErrors: [],
          scaleDiffs: [
            { grupo: 'XV', currentCents: 441000, detectedCents: 441000, conflictValuesCents: [441000], workerCount: 18 },
            { grupo: 'XIX', currentCents: 531000, detectedCents: 531000, conflictValuesCents: [531000], workerCount: 24 },
          ],
          diffVsDb: {
            period: chosenPeriod,
            existingMonthId: existing?.monthId ?? null,
            existingMonthLabel: existing?.label ?? null,
            existingClosed: existing?.closed ?? false,
            newWorkersCount: existing ? 2 : feb.length,
            updatedWorkersCount: existing ? 4 : 0,
            unchangedWorkersCount: existing ? Math.max(0, feb.length - 6) : 0,
            removedWorkersCount: 0,
            vacantCount: feb.filter((w) => !w.plazaOcupada).length,
            cuadrosCount: feb.filter((w) => w.esCuadro).length,
            legacyCuadroRows: 0,
            newAreas: [],
            newCargos: ['Coordinador de Guardia'],
            newGrupos: [],
            newCategorias: [],
            sampleDiffs: existing
              ? [
                  `Comparado contra ${existing.label} (${existing.period})`,
                  'Alta simulada: Dr. Mateo Ejemplo Nuevo (Plantilla)',
                  'Cambio salarial en 4 plazas médicas',
                ]
              : [`Periodo nuevo ${chosenPeriod}: todas las filas ingresarán como altas.`],
          },
          previewWorkers: feb.slice(0, 60).map((w, i) => ({
            rowNumber: i + 3,
            idTarjeta: w.idTarjeta ?? null,
            estamento: w.estamento,
            nombre: w.nombre,
            ci: w.ci,
            plaza: w.plaza,
            cargo: w.cargo,
            vinculo: w.vinculo,
            esCuadro: w.esCuadro,
            plazaOcupada: w.plazaOcupada,
            enMision: w.enMision,
            certificadoMedico: w.certificadoMedico,
            licenciaMaternidad: w.licenciaMaternidad,
            calculatedTotalCents: w.calculatedTotalCents,
          })),
        },
      ],
    };
  },

  async importExcelWithOptions(
    filePath: string,
    mappings: ImportSheetMapping[],
    options: ImportExecutionOptions
  ): Promise<ImportSummary[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<ImportSummary[]>('cmd_import_excel_with_options', {
        filePath,
        mappings,
        options,
      });
    }
    // Simulación honesta en vista previa web
    const db = loadPreviewDb();
    const out: ImportSummary[] = [];
    for (const m of mappings.filter((x) => x.selected)) {
      db.backups.unshift(createMockBackup(`import-${m.targetPeriod}`));
      let targetMonth = db.months.find((x) => x.period === m.targetPeriod);
      if (options.importMonth) {
        if (!targetMonth) {
          targetMonth = {
            monthId: uid('m'),
            period: m.targetPeriod,
            label: formatPeriodLabel(m.targetPeriod),
            closed: false,
            sourceNote: `Importado (vista previa) · ${m.sheetName}`,
            createdAt: new Date().toISOString(),
            updatedAt: new Date().toISOString(),
          };
          db.months.push(targetMonth);
          db.workersByMonth[targetMonth.monthId] = structuredClone(
            db.workersByMonth['m-2025-02'] ?? []
          ).map((w) => ({ ...w, id: uid('imp'), monthId: targetMonth!.monthId }));
        }
      }
      out.push({
        monthId: targetMonth?.monthId ?? 'preview',
        period: m.targetPeriod,
        importedWorkers: options.importMonth ? (db.workersByMonth[targetMonth?.monthId ?? 'm-2025-02'] ?? []).length : 0,
        catalogsAdded: options.importCatalogs ? 1 : 0,
        scalesUpdated: options.importScales ? 1 : 0,
        schemaAdded: options.importSchema ? 0 : 0,
        separatorsSkipped: 11,
        auditItemsCreated: 0,
        backupPath: db.backups[0]?.path ?? null,
        rowErrors: [],
      });
    }
    savePreviewDb(db);
    return out;
  },

  async pickAndPreviewExcel(): Promise<{ filePath: string; sheets: ImportSheetPreview[] } | null> {
    if (!IS_TAURI_RUNTIME) {
      throw new Error('El selector de archivos Excel nativo está disponible en la aplicación Windows Tauri.');
    }
    const chosen = await openDialog({
      multiple: false,
      directory: false,
      filters: [{ name: 'Libros de Excel', extensions: ['xlsx', 'xlsm', 'xls'] }],
    });
    if (!chosen || typeof chosen !== 'string') {
      return null;
    }
    const rawSheets = await tauriInvoke<Array<Omit<ImportSheetPreview, 'selected' | 'yearOverride' | 'monthOverride' | 'replaceExisting' | 'columnOverrides'>>>(
      'cmd_preview_excel',
      { filePath: chosen }
    );
    const defaultYear = String(new Date().getFullYear());
    const sheets: ImportSheetPreview[] = rawSheets.map((s) => {
      const [detYear, detMonth] = (s.detectedPeriod ?? '').split('-');
      return {
        ...s,
        selected: s.estimatedWorkers > 0,
        yearOverride: detYear && /^\d{4}$/.test(detYear) ? detYear : defaultYear,
        monthOverride: detMonth && /^\d{2}$/.test(detMonth) ? detMonth : '',
        replaceExisting: false,
        columnOverrides: {},
      };
    });
    return { filePath: chosen, sheets };
  },

  async importExcel(filePath: string, mappings: ImportSheetMapping[]): Promise<ImportSummary[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<ImportSummary[]>('cmd_import_excel', { filePath, mappings });
    }
    throw new Error('La importación Excel real con calamine se ejecuta en la aplicación Tauri.');
  },

  async exportWorkbook(
    scope: ExportScope,
    defaultFilename: string
  ): Promise<{ cancelled: boolean; exportedCount: number; outputPath?: string }> {
    if (IS_TAURI_RUNTIME) {
      const outputPath = await saveDialog({
        defaultPath: defaultFilename,
        filters: [{ name: 'Libro Excel (.xlsx)', extensions: ['xlsx'] }],
      });
      if (!outputPath) {
        return { cancelled: true, exportedCount: 0 };
      }
      const exportedCount = await tauriInvoke<number>('cmd_export_excel', {
        outputPath,
        scope,
      });
      return { cancelled: false, exportedCount, outputPath };
    }

    const db = loadPreviewDb();
    if (scope.kind === 'clean_template') {
      downloadRealXlsxWorkbook(defaultFilename, [], db.schema);
      return { cancelled: false, exportedCount: 0 };
    }
    let selectedMonths: MonthRecord[] = [];
    if (scope.kind === 'single_month') {
      selectedMonths = db.months.filter((m) => m.monthId === scope.monthId);
    } else if (scope.kind === 'range') {
      selectedMonths = db.months
        .filter((m) => m.period >= scope.fromPeriod && m.period <= scope.toPeriod)
        .sort((a, b) => a.period.localeCompare(b.period));
    } else if (scope.kind === 'full_year') {
      const prefix = `${scope.year}-`;
      selectedMonths = db.months
        .filter((m) => m.period.startsWith(prefix))
        .sort((a, b) => a.period.localeCompare(b.period));
    }
    const sheets = selectedMonths.map((month) => ({
      month,
      workers: db.workersByMonth[month.monthId] ?? [],
    }));
    downloadRealXlsxWorkbook(defaultFilename, sheets, db.schema);
    return {
      cancelled: false,
      exportedCount: sheets.reduce((acc, s) => acc + s.workers.length, 0),
    };
  },

  async listBackups(): Promise<BackupInfo[]> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<BackupInfo[]>('cmd_list_backups');
    }
    return loadPreviewDb().backups;
  },

  async createVerifiedBackupNow(): Promise<BackupInfo> {
    if (IS_TAURI_RUNTIME) {
      return tauriInvoke<BackupInfo>('cmd_create_backup');
    }
    const db = loadPreviewDb();
    const backup = createMockBackup('manual');
    db.backups.unshift(backup);
    savePreviewDb(db);
    return backup;
  },

  async pickBackupFile(): Promise<string | null> {
    if (!IS_TAURI_RUNTIME) {
      throw new Error('La selección de archivos de respaldo requiere la aplicación Windows Tauri.');
    }
    const chosen = await openDialog({
      multiple: false,
      directory: false,
      filters: [{ name: 'Respaldo SQLite', extensions: ['sqlite', 'db'] }],
    });
    return typeof chosen === 'string' ? chosen : null;
  },

  async restoreBackup(
    backupPath: string,
    expectedSha256: string | null,
    typedConfirmation: string
  ): Promise<RestoreBackupResult> {
    if (IS_TAURI_RUNTIME) {
      const res = await tauriInvoke<RestoreBackupResult>('cmd_restore_backup', {
        backupPath,
        expectedSha256: expectedSha256 && expectedSha256.trim() ? expectedSha256.trim() : null,
        typedConfirmation,
      });
      useAppStore.getState().setSession(null);
      return res;
    }
    throw new Error(
      'La restauración verificada con intercambio atómico solo se ejecuta en la aplicación Windows SQLite.'
    );
  },
};
