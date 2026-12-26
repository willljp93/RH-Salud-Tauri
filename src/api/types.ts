export const APP_VERSION = '0.4.0';
export const APP_BUILD = 'build 2026.12.0';

export const ESTAMENTOS = [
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
  avatarData?: string | null;
}

export interface LoginUserProfile {
  id: string;
  username: string;
  displayName: string;
  role: UserRole;
  avatarData?: string | null;
}

export interface SystemUiSettings {
  loginPickerEnabled: boolean;
  showAvatarsInLogin: boolean;
  institutionName: string;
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
  avatarData?: string | null;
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
  idTarjeta?: number | null;
  estamento: string;
  nombre: string;
  categoria: string; // C, T, S, O, A
  grupo: string; // IV–XXV
  ci: string; // 11 dígitos en texto (o '' en vacante / sin CI)
  plaza: string;
  cargo: string;
  vinculo: 'Plantilla' | 'Pluriempleo' | 'Contrato Determinado' | 'Misión';
  plazaOcupada: boolean;
  enMision: boolean;
  esCuadro: boolean;
  certificadoMedico: boolean;
  licenciaMaternidad: boolean;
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
  cuadroCount?: number;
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
  includeVacantes?: boolean;
  soloCuadros?: boolean;
  groupBy?: string;
  sortBy?: string;
  sortDir?: 'asc' | 'desc';
  page?: number;
  pageSize?: number;
}

export interface WorkerPageResult {
  items: WorkerRecord[];
  filteredIds: string[];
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

export interface ApprovedPosition {
  id: string;
  year: number;
  areaLabel: string;
  cargoLabel: string;
  approvedCount: number;
  note: string;
  updatedAt: string;
}

export interface ApprovedPositionSummaryRow {
  id?: string | null;
  year: number;
  areaLabel: string;
  cargoLabel: string;
  approvedCount: number;
  occupiedCount: number;
  vacantCount: number;
  missingCount: number;
  registeredGap: number;
  note: string;
}

export interface ApprovedPositionsOverview {
  year: number;
  monthId?: string | null;
  totalApproved: number;
  totalOccupied: number;
  totalVacantRegistered: number;
  totalMissing: number;
  rows: ApprovedPositionSummaryRow[];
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
    | 'missing_ci'
    | 'group_normalized'
    | 'invalid_money'
    | 'duplicate_ci'
    | 'duplicate_card_id'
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
  groupBy?: 'estamento' | 'estamento_con_cuadros' | 'categoria' | 'grupo' | 'vinculo';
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

export interface ExcelDetectedColumn {
  index: number;
  letter: string;
  headerText: string;
  mappedKey: string | null;
  inferredType?: FieldType | null;
}

export interface ExcelScaleDiff {
  grupo: string;
  currentCents: number | null;
  detectedCents: number;
  conflictValuesCents: number[];
  workerCount: number;
}

export interface ExcelDiffSummary {
  period: string;
  existingMonthId: string | null;
  existingMonthLabel: string | null;
  existingClosed: boolean;
  newWorkersCount: number;
  updatedWorkersCount: number;
  unchangedWorkersCount: number;
  removedWorkersCount: number;
  vacantCount: number;
  cuadrosCount: number;
  legacyCuadroRows: number;
  newAreas: string[];
  newCargos: string[];
  newGrupos: string[];
  newCategorias: string[];
  sampleDiffs: string[];
}

export interface ExcelPreviewWorker {
  rowNumber: number;
  idTarjeta: number | null;
  estamento: string;
  nombre: string;
  ci: string;
  plaza: string;
  cargo: string;
  vinculo: string;
  esCuadro: boolean;
  plazaOcupada: boolean;
  enMision: boolean;
  certificadoMedico: boolean;
  licenciaMaternidad: boolean;
  calculatedTotalCents: number;
}

export interface ExcelSheetAnalysis {
  sheetName: string;
  fileSha256?: string;
  detectedPeriod: string | null;
  estimatedWorkers: number;
  vacantCount: number;
  cuadrosCount: number;
  legacyCuadroRows: number;
  separatorsSkipped: number;
  detectedSeparators: string[];
  detectedColumns: ExcelDetectedColumn[];
  totalCalculatedCents: number;
  totalExcelCents: number;
  reconciliationDiffCents: number;
  auditWarnings: number;
  rowErrors: string[];
  diffVsDb: ExcelDiffSummary | null;
  scaleDiffs?: ExcelScaleDiff[];
  previewWorkers: ExcelPreviewWorker[];
}

export interface ImportExecutionOptions {
  importMonth: boolean;
  importCatalogs: boolean;
  importScales: boolean;
  importSchema: boolean;
  strategy: 'merge' | 'replace';
  legacyCuadroArea?: string | null;
  expectedFileSha256?: string | null;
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
  catalogsAdded: number;
  scalesUpdated: number;
  schemaAdded: number;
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

export type IndicatorKey =
  | 'cuadro'
  | 'mision'
  | 'pluriempleo'
  | 'certificado_medico'
  | 'licencia_maternidad'
  | 'contrato_determinado'
  | 'vacante'
  | 'sin_ci'
  | 'auditoria';

export type IndicatorDisplayMode = 'tag' | 'column' | 'hidden';
