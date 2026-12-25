export const APP_VERSION = '0.3.0';
export const APP_BUILD = 'build 2025.03.0';

export const ESTAMENTOS = [
  'Cuadros',
  'Médicos',
  'Estomatólogos',
  'Enfermería Superior',
  'Enfermeras Técnicas',
  'Tecnólogos',
  'Técnicos',
  'Operarios',
  'Servicios',
  'Administrativos',
] as const;

export type Estamento = (typeof ESTAMENTOS)[number];
export type UserRole = 'admin' | 'reader';

export interface UserAccount {
  id: string;
  username: string;
  displayName: string;
  role: UserRole;
  canExport: boolean;
  mustChangePassword: boolean;
  active: boolean;
  createdAt: string;
}

export interface SessionInfo {
  user: UserAccount;
  token: string;
  expiresAt: string;
}

export interface BootstrapResult {
  session: SessionInfo;
  recoveryCode: string;
}

export interface PasswordResetResult {
  newRecoveryCode: string;
}

export interface AdminUserSaveInput {
  id?: string | null;
  username: string;
  displayName: string;
  role: UserRole;
  canExport: boolean;
  active: boolean;
  initialPassword?: string | null;
}

export interface AdminUserSaveResult {
  users: UserAccount[];
  recoveryCode?: string | null;
  temporaryPassword?: string | null;
}

export interface AuthAuditEntry {
  id: string;
  eventType: string;
  username: string;
  userId?: string | null;
  success: boolean;
  detail: string;
  createdAt: string;
}

export interface MonthRecord {
  monthId: string;
  period: string; // YYYY-MM
  label: string;
  closed: boolean;
  sourceNote: string;
  createdAt: string;
  updatedAt: string;
}

export interface WorkerRecord {
  id: string;
  monthId: string;
  rowOrder: number;
  estamento: string;
  nombre: string;
  categoria: string; // C, T, S, O, A
  grupo: string; // IV–XXV
  ci: string; // 11-digit string preserving leading zeros
  plaza: string; // "Plantilla", "Pluriempleo", etc. (permite pluriempleo con mismo CI)
  cargo: string;
  vinculo: 'Plantilla' | 'Pluriempleo' | 'Contrato Determinado' | 'Misión';
  plazaOcupada: boolean;
  enMision: boolean;
  excelTotalCents: number | null;
  fields: Record<string, number | string | boolean | null>;
  calculatedTotalCents: number;
  updatedAt: string;
}

export interface GroupSummary {
  groupKey: string;
  label: string;
  count: number;
  occupiedCount: number;
  vacantCount: number;
  misionCount: number;
  pluriempleoCount: number;
  totalCents: number;
}

export interface WorkerQuery {
  monthId: string;
  search?: string;
  estamentos?: string[];
  vinculos?: string[];
  grupos?: string[];
  cargos?: string[];
  plazas?: string[];
  plazaOcupada?: boolean;
  groupBy?: string;
  page?: number;
  pageSize?: number;
}

export interface WorkerPageResult {
  items: WorkerRecord[];
  totalCount: number;
  filteredCount: number;
  grandTotalCents: number;
  groupSummaries: GroupSummary[];
  page: number;
  pageSize: number;
}

export type FieldType =
  | 'money'
  | 'text'
  | 'integer'
  | 'ci11'
  | 'catalog'
  | 'boolean'
  | 'date'
  | 'decimal_percent'
  | 'long_text'
  | 'calculated';

export interface SchemaColumn {
  key: string;
  label: string;
  fieldType: FieldType;
  note: string;
  sortOrder: number;
  visible: boolean;
  sumsToTotal: boolean;
  excelCol: string | null;
  required: boolean;
  uniqueInMonth: boolean;
  defaultValue: string | null;
  catalogKey: string | null;
  formula: string | null;
  format: string | null;
  width: number;
  editableByRole: 'admin' | 'none';
  exportable: boolean;
  lockedBase: boolean;
}

export interface CatalogItem {
  id: string;
  catalogKey: 'estamentos' | 'categorias' | 'grupos' | 'vinculos' | 'cargos';
  code: string;
  label: string;
  sortOrder: number;
  active: boolean;
}

export interface SalaryScale {
  grupo: string;
  salarioEscalaCents: number;
  description: string;
  sortOrder: number;
  effectiveFrom?: string | null;
}

export type AuditSeverity = 'error' | 'warning' | 'info';
export type AuditStatus = 'open' | 'applied' | 'ignored';

export interface AuditItem {
  id: string;
  monthId: string;
  workerId: string | null;
  workerName: string;
  ci: string;
  kind:
    | 'total_mismatch'
    | 'invalid_ci'
    | 'group_normalized'
    | 'invalid_money'
    | 'duplicate_ci'
    | 'unknown_catalog';
  severity: AuditSeverity;
  message: string;
  fieldKey: string | null;
  currentValue: string;
  suggestedValue: string | null;
  status: AuditStatus;
  createdAt: string;
}

export interface AuditBatchOutcome {
  id: string;
  status: 'applied' | 'ignored' | 'reopened' | 'not_applied' | 'error';
  reason: string;
}

export interface AuditBatchResult {
  items: AuditItem[];
  appliedCount: number;
  ignoredCount: number;
  reopenedCount: number;
  notAppliedCount: number;
  errorCount: number;
  outcomes: AuditBatchOutcome[];
}

export interface DashboardWidget {
  id: string;
  kind: 'kpi' | 'chart';
  title: string;
  subtitle: string;
  metric: 'count' | 'sum' | 'avg' | 'vacantes' | 'pluriempleo' | 'mision';
  columnKey: string;
  groupBy?: 'estamento' | 'categoria' | 'grupo' | 'vinculo';
  chartType?: 'bar' | 'line' | 'pie' | 'stacked_bar';
  sortOrder: number;
  filterKey?: string;
  filterValue?: string;
}

export interface DashboardKpiValue {
  widgetId: string;
  value: number;
}

export interface DashboardChartPoint {
  label: string;
  value: number;
  rawValue: number;
}

export interface DashboardChartData {
  widgetId: string;
  points: DashboardChartPoint[];
}

export interface DashboardFilter {
  search?: string;
  estamentos?: string[];
  vinculos?: string[];
  grupos?: string[];
  cargos?: string[];
  plazas?: string[];
  plazaOcupada?: boolean;
}

export interface DashboardSummaryResponse {
  monthId: string;
  totalWorkerCount: number;
  workerCount: number;
  kpis: DashboardKpiValue[];
  charts: DashboardChartData[];
}

export interface ComparisonEstamentoRow {
  estamento: string;
  baseCount: number;
  targetCount: number;
  deltaCount: number;
  baseTotalCents: number;
  targetTotalCents: number;
  deltaTotalCents: number;
}

export interface ComparisonMovement {
  id: string;
  ci: string;
  plaza: string;
  nombre: string;
  estamento: string;
  kind: 'alta' | 'baja' | 'cambio';
  detail: string;
  baseTotalCents: number;
  targetTotalCents: number;
  deltaCents: number;
}

export interface ComparisonReport {
  baseMonthId: string;
  targetMonthId: string;
  baseCount: number;
  targetCount: number;
  baseTotalCents: number;
  targetTotalCents: number;
  estamentos: ComparisonEstamentoRow[];
  movements: ComparisonMovement[];
}

export interface BackupInfo {
  id: string;
  path: string;
  sha256: string;
  bytes: number;
  integrityOk: boolean;
  verifiedTables: string;
  createdAt: string;
}

export interface RestoreBackupResult {
  restoredFromPath: string;
  restoredSha256: string;
  safetyBackup: BackupInfo;
  verifiedTables: string;
  revokedSessions: number;
}

export interface ImportSheetPreview {
  sheetName: string;
  detectedPeriod: string | null;
  estimatedWorkers: number;
  detectedSeparators: string[];
  totalCalculatedCents: number;
  totalExcelCents: number;
  auditWarnings: number;
  sampleRows: string[];
  rowErrors: string[];
  selected: boolean;
  yearOverride: string;
  monthOverride: string;
  replaceExisting: boolean;
  columnOverrides: Record<string, string>;
}

export interface ImportSheetMapping {
  sheetName: string;
  targetPeriod: string;
  selected: boolean;
  replaceExisting: boolean;
  columnOverrides: Record<string, string>;
}

export interface ImportSummary {
  monthId: string;
  period: string;
  importedWorkers: number;
  separatorsSkipped: number;
  auditItemsCreated: number;
  backupPath?: string | null;
  rowErrors: string[];
}

export type ExportScope =
  | { kind: 'single_month'; monthId: string }
  | { kind: 'range'; fromPeriod: string; toPeriod: string }
  | { kind: 'full_year'; year: number }
  | { kind: 'clean_template' };
