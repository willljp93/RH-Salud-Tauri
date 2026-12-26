/**
 * Datos 100% FICTICIOS exclusivos para el entorno de vista previa web en AI Studio.
 * Ningún nombre ni Carnet de Identidad es real.
 * La app de escritorio Tauri arranca con una base SQLite vacía en %LOCALAPPDATA% sin datos demo.
 */
import type {
  ApprovedPosition,
  AuditItem,
  CatalogItem,
  DashboardWidget,
  MonthRecord,
  SalaryScale,
  SchemaColumn,
  SystemUiSettings,
  UserAccount,
  WorkerRecord,
} from './types';

export const DEFAULT_SCHEMA_COLUMNS: SchemaColumn[] = [
  { key: 'id_tarjeta', label: 'ID Tarjeta', fieldType: 'integer', note: 'Número consecutivo anual de tarjeta RRHH', sortOrder: 5, visible: true, sumsToTotal: false, excelCol: null, required: false, uniqueInMonth: false, defaultValue: null, catalogKey: null, formula: null, format: null, width: 88, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'nombre', label: 'Nombre y apellidos', fieldType: 'text', note: 'Columna A Excel', sortOrder: 10, visible: true, sumsToTotal: false, excelCol: 'A', required: true, uniqueInMonth: false, defaultValue: null, catalogKey: null, formula: null, format: null, width: 240, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'categoria', label: 'Cat.', fieldType: 'catalog', note: 'Categoría ocupacional (C, T, S, O, A)', sortOrder: 20, visible: true, sumsToTotal: false, excelCol: 'B', required: true, uniqueInMonth: false, defaultValue: null, catalogKey: 'categorias', formula: null, format: null, width: 68, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'grupo', label: 'Grupo', fieldType: 'catalog', note: 'Grupo escala romana IV–XXV', sortOrder: 30, visible: true, sumsToTotal: false, excelCol: 'C', required: true, uniqueInMonth: false, defaultValue: null, catalogKey: 'grupos', formula: null, format: null, width: 78, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'ci', label: 'CI', fieldType: 'ci11', note: '11 dígitos texto (vacío en vacantes)', sortOrder: 40, visible: true, sumsToTotal: false, excelCol: 'D', required: false, uniqueInMonth: false, defaultValue: null, catalogKey: null, formula: null, format: '00000000000', width: 126, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'plaza', label: 'Plaza', fieldType: 'text', note: 'Identificador de plaza (permite pluriempleo con mismo CI)', sortOrder: 45, visible: false, sumsToTotal: false, excelCol: null, required: true, uniqueInMonth: false, defaultValue: 'Plantilla', catalogKey: null, formula: null, format: null, width: 125, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'cargo', label: 'Cargo actual', fieldType: 'catalog', note: 'Columna E Excel', sortOrder: 50, visible: true, sumsToTotal: false, excelCol: 'E', required: true, uniqueInMonth: false, defaultValue: null, catalogKey: 'cargos', formula: null, format: null, width: 205, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'estamento', label: 'Área', fieldType: 'catalog', note: 'Área / sección organizativa de plantilla', sortOrder: 55, visible: true, sumsToTotal: false, excelCol: null, required: true, uniqueInMonth: false, defaultValue: null, catalogKey: 'estamentos', formula: null, format: null, width: 155, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'es_cuadro', label: 'Cuadro', fieldType: 'boolean', note: 'Marcador Sí/No de dirigente (conserva su Área)', sortOrder: 56, visible: false, sumsToTotal: false, excelCol: null, required: false, uniqueInMonth: false, defaultValue: 'No', catalogKey: null, formula: null, format: null, width: 82, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'vinculo', label: 'Vínculo', fieldType: 'catalog', note: 'Subsección: Plantilla, Pluriempleo, Contrato Determinado, Misión', sortOrder: 58, visible: true, sumsToTotal: false, excelCol: null, required: true, uniqueInMonth: false, defaultValue: 'Plantilla', catalogKey: 'vinculos', formula: null, format: null, width: 145, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'sal_escala', label: 'Sal. Escala', fieldType: 'money', note: 'Columna F Excel (desde escala salarial)', sortOrder: 60, visible: true, sumsToTotal: true, excelCol: 'F', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 118, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'antig_anios', label: 'Antig. años', fieldType: 'integer', note: 'Columna G Excel (oculta por defecto, no suma)', sortOrder: 70, visible: false, sumsToTotal: false, excelCol: 'G', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'años', width: 92, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'antiguedad', label: 'Antigüedad', fieldType: 'money', note: 'Columna H Excel', sortOrder: 80, visible: true, sumsToTotal: true, excelCol: 'H', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 112, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'antig_1', label: 'Antigüedad 1', fieldType: 'money', note: 'Columna I sin encabezado (renombrable)', sortOrder: 90, visible: false, sumsToTotal: true, excelCol: 'I', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 108, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'antig_2', label: 'Antigüedad 2', fieldType: 'money', note: 'Columna J sin encabezado (renombrable)', sortOrder: 100, visible: false, sumsToTotal: true, excelCol: 'J', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 108, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'antig_3', label: 'Antigüedad 3', fieldType: 'money', note: 'Columna K sin encabezado (renombrable)', sortOrder: 110, visible: false, sumsToTotal: true, excelCol: 'K', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 108, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'antig_4', label: 'Antigüedad 4', fieldType: 'money', note: 'Columna L sin encabezado (renombrable)', sortOrder: 120, visible: false, sumsToTotal: true, excelCol: 'L', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 108, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'cond_laborables', label: 'Cond. Laborables', fieldType: 'money', note: 'Columna M Excel', sortOrder: 130, visible: true, sumsToTotal: true, excelCol: 'M', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 122, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'cond_especiales', label: 'Cond. Especiales', fieldType: 'money', note: 'Columna N Excel', sortOrder: 140, visible: true, sumsToTotal: true, excelCol: 'N', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 122, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'sium', label: 'SIUM', fieldType: 'money', note: 'Columna O Excel (oculta, SÍ suma)', sortOrder: 150, visible: false, sumsToTotal: true, excelCol: 'O', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 102, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'maestria', label: 'Maestría', fieldType: 'money', note: 'Columna P Excel', sortOrder: 160, visible: true, sumsToTotal: true, excelCol: 'P', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 105, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'cat_docente', label: 'Cat. Docente', fieldType: 'money', note: 'Columna Q Excel', sortOrder: 170, visible: true, sumsToTotal: true, excelCol: 'Q', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 108, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'prov_r', label: 'Provisional R', fieldType: 'money', note: 'Columna R sin encabezado (renombrable)', sortOrder: 180, visible: false, sumsToTotal: true, excelCol: 'R', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 108, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'prov_s', label: 'Provisional S', fieldType: 'money', note: 'Columna S sin encabezado (renombrable)', sortOrder: 190, visible: false, sumsToTotal: true, excelCol: 'S', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 108, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'as_doc', label: 'A.S. DOC', fieldType: 'money', note: 'Columna T Excel (oculta, SÍ suma)', sortOrder: 200, visible: false, sumsToTotal: true, excelCol: 'T', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 102, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'pac_hosp', label: 'Pac. Hosp.', fieldType: 'money', note: 'Columna U Excel', sortOrder: 210, visible: true, sumsToTotal: true, excelCol: 'U', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 112, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'c_espc', label: 'C. ESPC', fieldType: 'money', note: 'Columna V Excel', sortOrder: 220, visible: false, sumsToTotal: true, excelCol: 'V', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 102, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'g_elec', label: 'G. ELEC', fieldType: 'money', note: 'Columna W Excel (oculta, SÍ suma)', sortOrder: 230, visible: false, sumsToTotal: true, excelCol: 'W', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 102, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'ptes_hosp_x', label: 'Ptes. Hosp (X)', fieldType: 'money', note: 'Columna X Excel (oculta, SÍ suma)', sortOrder: 240, visible: false, sumsToTotal: true, excelCol: 'X', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 112, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'guayabo', label: 'Guayabo', fieldType: 'money', note: 'Columna Y Excel', sortOrder: 250, visible: true, sumsToTotal: true, excelCol: 'Y', required: false, uniqueInMonth: false, defaultValue: '0', catalogKey: null, formula: null, format: 'CUP', width: 102, editableByRole: 'admin', exportable: true, lockedBase: false },
  { key: 'certificado_medico', label: 'Cert. médico', fieldType: 'boolean', note: 'Certificado médico vigente', sortOrder: 252, visible: false, sumsToTotal: false, excelCol: null, required: false, uniqueInMonth: false, defaultValue: 'No', catalogKey: null, formula: null, format: null, width: 104, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'licencia_maternidad', label: 'Lic. maternidad', fieldType: 'boolean', note: 'Licencia de maternidad activa', sortOrder: 254, visible: false, sumsToTotal: false, excelCol: null, required: false, uniqueInMonth: false, defaultValue: 'No', catalogKey: null, formula: null, format: null, width: 114, editableByRole: 'admin', exportable: true, lockedBase: true },
  { key: 'total_calculado', label: 'Total a cobrar', fieldType: 'calculated', note: 'Suma de todas las columnas monetarias (incluye ocultas). Audita contra columna Z.', sortOrder: 260, visible: true, sumsToTotal: false, excelCol: 'Z', required: false, uniqueInMonth: false, defaultValue: null, catalogKey: null, formula: 'SUM(sumsToTotal)', format: 'CUP', width: 138, editableByRole: 'none', exportable: true, lockedBase: true },
];

export const DEFAULT_SALARY_SCALES: SalaryScale[] = [
  { grupo: 'IV', salarioEscalaCents: 245000, description: 'Servicios básicos', sortOrder: 10 },
  { grupo: 'VI', salarioEscalaCents: 281000, description: 'Operarios generales', sortOrder: 20 },
  { grupo: 'VIII', salarioEscalaCents: 311000, description: 'Operarios calificados', sortOrder: 30 },
  { grupo: 'X', salarioEscalaCents: 341000, description: 'Auxiliares y soporte', sortOrder: 40 },
  { grupo: 'XI', salarioEscalaCents: 361000, description: 'Técnicos nivel medio', sortOrder: 50 },
  { grupo: 'XII', salarioEscalaCents: 381000, description: 'Enfermería técnica / Admin', sortOrder: 60 },
  { grupo: 'XIV', salarioEscalaCents: 421000, description: 'Tecnólogos de la salud', sortOrder: 70 },
  { grupo: 'XV', salarioEscalaCents: 441000, description: 'Lic. Enfermería / Especialistas', sortOrder: 80 },
  { grupo: 'XVII', salarioEscalaCents: 481000, description: 'Médicos / Estomatólogos', sortOrder: 90 },
  { grupo: 'XIX', salarioEscalaCents: 531000, description: 'Especialistas II grado', sortOrder: 100 },
  { grupo: 'XXI', salarioEscalaCents: 581000, description: 'Cuadros de dirección', sortOrder: 110 },
  { grupo: 'XXV', salarioEscalaCents: 671000, description: 'Alta dirección hospitalaria', sortOrder: 120 },
];

export const DEFAULT_CATALOGS: CatalogItem[] = [
  { id: 'est-2', catalogKey: 'estamentos', code: 'A1', label: 'Médicos', sortOrder: 10, active: true },
  { id: 'est-3', catalogKey: 'estamentos', code: 'A2', label: 'Estomatólogos', sortOrder: 20, active: true },
  { id: 'est-4', catalogKey: 'estamentos', code: 'A3', label: 'Enfermería Superior', sortOrder: 30, active: true },
  { id: 'est-5', catalogKey: 'estamentos', code: 'A4', label: 'Enfermeras Técnicas', sortOrder: 40, active: true },
  { id: 'est-6', catalogKey: 'estamentos', code: 'A5', label: 'Tecnólogos', sortOrder: 50, active: true },
  { id: 'est-7', catalogKey: 'estamentos', code: 'A6', label: 'Técnicos', sortOrder: 60, active: true },
  { id: 'est-8', catalogKey: 'estamentos', code: 'A7', label: 'Operarios', sortOrder: 70, active: true },
  { id: 'est-9', catalogKey: 'estamentos', code: 'A8', label: 'Servicios', sortOrder: 80, active: true },
  { id: 'est-10', catalogKey: 'estamentos', code: 'A9', label: 'Administrativos', sortOrder: 90, active: true },
  { id: 'cat-C', catalogKey: 'categorias', code: 'C', label: 'C — Cuadros', sortOrder: 10, active: true },
  { id: 'cat-T', catalogKey: 'categorias', code: 'T', label: 'T — Técnicos', sortOrder: 20, active: true },
  { id: 'cat-S', catalogKey: 'categorias', code: 'S', label: 'S — Servicios', sortOrder: 30, active: true },
  { id: 'cat-O', catalogKey: 'categorias', code: 'O', label: 'O — Operarios', sortOrder: 40, active: true },
  { id: 'cat-A', catalogKey: 'categorias', code: 'A', label: 'A — Administrativos', sortOrder: 50, active: true },
  { id: 'vin-PL', catalogKey: 'vinculos', code: 'PL', label: 'Plantilla', sortOrder: 10, active: true },
  { id: 'vin-PM', catalogKey: 'vinculos', code: 'PM', label: 'Pluriempleo', sortOrder: 20, active: true },
  { id: 'vin-CD', catalogKey: 'vinculos', code: 'CD', label: 'Contrato Determinado', sortOrder: 30, active: true },
  { id: 'vin-MI', catalogKey: 'vinculos', code: 'MI', label: 'Misión', sortOrder: 40, active: true },
  { id: 'grp-IV', catalogKey: 'grupos', code: 'IV', label: 'IV', sortOrder: 10, active: true },
  { id: 'grp-VI', catalogKey: 'grupos', code: 'VI', label: 'VI', sortOrder: 20, active: true },
  { id: 'grp-VIII', catalogKey: 'grupos', code: 'VIII', label: 'VIII', sortOrder: 30, active: true },
  { id: 'grp-X', catalogKey: 'grupos', code: 'X', label: 'X', sortOrder: 40, active: true },
  { id: 'grp-XI', catalogKey: 'grupos', code: 'XI', label: 'XI', sortOrder: 50, active: true },
  { id: 'grp-XII', catalogKey: 'grupos', code: 'XII', label: 'XII', sortOrder: 60, active: true },
  { id: 'grp-XIV', catalogKey: 'grupos', code: 'XIV', label: 'XIV', sortOrder: 70, active: true },
  { id: 'grp-XV', catalogKey: 'grupos', code: 'XV', label: 'XV', sortOrder: 80, active: true },
  { id: 'grp-XVII', catalogKey: 'grupos', code: 'XVII', label: 'XVII', sortOrder: 90, active: true },
  { id: 'grp-XIX', catalogKey: 'grupos', code: 'XIX', label: 'XIX', sortOrder: 100, active: true },
  { id: 'grp-XXI', catalogKey: 'grupos', code: 'XXI', label: 'XXI', sortOrder: 110, active: true },
  { id: 'grp-XXV', catalogKey: 'grupos', code: 'XXV', label: 'XXV', sortOrder: 120, active: true },
  { id: 'crg-1', catalogKey: 'cargos', code: 'DIR', label: 'Director de Hospital', sortOrder: 10, active: true },
  { id: 'crg-2', catalogKey: 'cargos', code: 'JEF', label: 'Jefe de Servicio Clínico', sortOrder: 20, active: true },
  { id: 'crg-3', catalogKey: 'cargos', code: 'MED1', label: 'Médico Especialista I Grado', sortOrder: 30, active: true },
  { id: 'crg-4', catalogKey: 'cargos', code: 'MED2', label: 'Médico Especialista II Grado', sortOrder: 40, active: true },
  { id: 'crg-5', catalogKey: 'cargos', code: 'EST', label: 'Estomatólogo General Integral', sortOrder: 50, active: true },
  { id: 'crg-6', catalogKey: 'cargos', code: 'ENFS', label: 'Licenciado en Enfermería', sortOrder: 60, active: true },
  { id: 'crg-7', catalogKey: 'cargos', code: 'ENFT', label: 'Enfermero Técnico', sortOrder: 70, active: true },
  { id: 'crg-8', catalogKey: 'cargos', code: 'TEC', label: 'Tecnólogo de Laboratorio', sortOrder: 80, active: true },
  { id: 'crg-9', catalogKey: 'cargos', code: 'IMAG', label: 'Técnico en Imagenología', sortOrder: 90, active: true },
  { id: 'crg-10', catalogKey: 'cargos', code: 'FARM', label: 'Técnico en Farmacia', sortOrder: 100, active: true },
  { id: 'crg-11', catalogKey: 'cargos', code: 'MANT', label: 'Operario de Mantenimiento', sortOrder: 110, active: true },
  { id: 'crg-12', catalogKey: 'cargos', code: 'AUX', label: 'Auxiliar de Limpieza Hospitalaria', sortOrder: 120, active: true },
  { id: 'crg-13', catalogKey: 'cargos', code: 'ECON', label: 'Especialista en Recursos Humanos', sortOrder: 130, active: true },
];

export const DEFAULT_APPROVED_POSITIONS: ApprovedPosition[] = [
  { id: 'apr-1', year: 2025, areaLabel: 'Médicos', cargoLabel: 'Director de Hospital', approvedCount: 2, note: 'Dirección médica', updatedAt: '2025-01-01T08:00:00Z' },
  { id: 'apr-2', year: 2025, areaLabel: 'Médicos', cargoLabel: 'Médico Especialista II Grado', approvedCount: 95, note: 'Guardias y consultas externas', updatedAt: '2025-01-01T08:00:00Z' },
  { id: 'apr-3', year: 2025, areaLabel: 'Estomatólogos', cargoLabel: 'Estomatólogo General Integral', approvedCount: 24, note: 'Clínica estomatológica', updatedAt: '2025-01-01T08:00:00Z' },
  { id: 'apr-4', year: 2025, areaLabel: 'Enfermería Superior', cargoLabel: 'Licenciado en Enfermería', approvedCount: 84, note: 'Salas clínicas y UCI', updatedAt: '2025-01-01T08:00:00Z' },
  { id: 'apr-5', year: 2025, areaLabel: 'Enfermeras Técnicas', cargoLabel: 'Enfermero Técnico', approvedCount: 102, note: 'Hospitalización', updatedAt: '2025-01-01T08:00:00Z' },
  { id: 'apr-6', year: 2025, areaLabel: 'Tecnólogos', cargoLabel: 'Tecnólogo de Laboratorio', approvedCount: 52, note: 'Laboratorio e imagenología', updatedAt: '2025-01-01T08:00:00Z' },
  { id: 'apr-7', year: 2025, areaLabel: 'Técnicos', cargoLabel: 'Técnico en Farmacia', approvedCount: 48, note: 'Farmacia y archivo', updatedAt: '2025-01-01T08:00:00Z' },
  { id: 'apr-8', year: 2025, areaLabel: 'Operarios', cargoLabel: 'Operario de Mantenimiento', approvedCount: 38, note: 'Electromedicina y calderas', updatedAt: '2025-01-01T08:00:00Z' },
  { id: 'apr-9', year: 2025, areaLabel: 'Servicios', cargoLabel: 'Auxiliar de Limpieza Hospitalaria', approvedCount: 56, note: 'Higiene y lavandería', updatedAt: '2025-01-01T08:00:00Z' },
  { id: 'apr-10', year: 2025, areaLabel: 'Administrativos', cargoLabel: 'Especialista en Recursos Humanos', approvedCount: 32, note: 'Economía y RRHH', updatedAt: '2025-01-01T08:00:00Z' },
];

export const DEFAULT_SYSTEM_UI_SETTINGS: SystemUiSettings = {
  loginPickerEnabled: true,
  showAvatarsInLogin: true,
  institutionName: 'Hospital Provincial Demo',
};

export const DEFAULT_PREVIEW_USERS: UserAccount[] = [
  {
    id: 'u-admin-preview',
    username: 'admin.preview',
    displayName: 'Dra. Elena Ficticia (Admin)',
    role: 'admin',
    canExport: true,
    mustChangePassword: false,
    active: true,
    createdAt: '2025-01-02T08:00:00Z',
    avatarData: null,
  },
  {
    id: 'u-lector-preview',
    username: 'consulta.preview',
    displayName: 'Lic. Marco Ficticio (Lector)',
    role: 'reader',
    canExport: true,
    mustChangePassword: false,
    active: true,
    createdAt: '2025-01-10T09:30:00Z',
    avatarData: null,
  },
  {
    id: 'u-lector-sinexp',
    username: 'auditor.lectura',
    displayName: 'Téc. Sofía Ficticia (Sin exportar)',
    role: 'reader',
    canExport: false,
    mustChangePassword: false,
    active: true,
    createdAt: '2025-02-01T10:15:00Z',
    avatarData: null,
  },
];

export const DEFAULT_DASHBOARD_WIDGETS: DashboardWidget[] = [
  { id: 'kpi-nomina', kind: 'kpi', title: 'Nómina total', subtitle: 'Fuente única calculada (incluye ocultas)', metric: 'sum', columnKey: 'total_calculado', sortOrder: 10 },
  { id: 'kpi-plazas', kind: 'kpi', title: 'Trabajadores activos', subtitle: 'Registros cubiertos del periodo', metric: 'count', columnKey: 'ci', sortOrder: 20 },
  { id: 'kpi-mision', kind: 'kpi', title: 'En misión', subtitle: 'Personal en colaboración externa', metric: 'mision', columnKey: 'vinculo', sortOrder: 30, filterKey: 'vinculo', filterValue: 'Misión' },
  { id: 'kpi-pluri', kind: 'kpi', title: 'Pluriempleo', subtitle: 'Vínculo secundario activo', metric: 'pluriempleo', columnKey: 'vinculo', sortOrder: 40, filterKey: 'vinculo', filterValue: 'Pluriempleo' },
  { id: 'kpi-vac', kind: 'kpi', title: 'Plazas vacantes', subtitle: 'Sin ocupación registrada', metric: 'vacantes', columnKey: 'plazaOcupada', sortOrder: 50 },
  { id: 'chart-est', kind: 'chart', title: 'Nómina por área', subtitle: 'Distribución en CUP calculada', metric: 'sum', columnKey: 'total_calculado', groupBy: 'estamento', chartType: 'bar', sortOrder: 60 },
  { id: 'chart-vin', kind: 'chart', title: 'Composición por vínculo', subtitle: 'Cantidad de trabajadores', metric: 'count', columnKey: 'ci', groupBy: 'vinculo', chartType: 'pie', sortOrder: 70 },
  { id: 'chart-grp', kind: 'chart', title: 'Masa salarial por grupo escala', subtitle: 'Grupos romanos IV–XXV', metric: 'sum', columnKey: 'total_calculado', groupBy: 'grupo', chartType: 'line', sortOrder: 80 },
];

export const DEFAULT_MONTHS: MonthRecord[] = [
  {
    monthId: 'm-2025-01',
    period: '2025-01',
    label: 'Enero 2025',
    closed: true,
    sourceNote: 'Mes ficticio de vista previa (cerrado)',
    createdAt: '2025-01-05T08:00:00Z',
    updatedAt: '2025-01-31T17:00:00Z',
  },
  {
    monthId: 'm-2025-02',
    period: '2025-02',
    label: 'Febrero 2025',
    closed: false,
    sourceNote: 'Estructura tipo hoja FEBRERO (datos ficticios)',
    createdAt: '2025-02-01T08:00:00Z',
    updatedAt: '2025-02-15T12:00:00Z',
  },
  {
    monthId: 'm-2025-03',
    period: '2025-03',
    label: 'Marzo 2025',
    closed: false,
    sourceNote: 'Copia ficticia con movimientos de ejemplo',
    createdAt: '2025-03-01T08:00:00Z',
    updatedAt: '2025-03-10T09:00:00Z',
  },
];

const FIRST_NAMES = [
  'Alejandra', 'Carlos', 'Daniela', 'Eduardo', 'Fernanda', 'Gabriel', 'Helena', 'Ignacio',
  'Jimena', 'Lucía', 'Mateo', 'Natalia', 'Óscar', 'Patricia', 'Raúl', 'Sofía', 'Tomás', 'Valeria',
  'Andrés', 'Beatriz', 'César', 'Diana', 'Esteban', 'Irene', 'Javier', 'Karina', 'Laura', 'Miguel',
];
const LAST_NAMES = [
  'Ejemplo', 'Muestra', 'Prueba', 'Modelo', 'Demo', 'Simulada', 'Ficticia', 'Norte',
  'Sierra', 'Valle', 'Costa', 'Soler', 'Vega', 'Ríos', 'Pardo', 'Núñez', 'Mora', 'Cano',
];

const AREA_CONFIG: Array<{
  estamento: string;
  cat: string;
  grupo: string;
  cargo: string;
  count: number;
  baseCents: number;
}> = [
  { estamento: 'Médicos', cat: 'T', grupo: 'XIX', cargo: 'Médico Especialista II Grado', count: 24, baseCents: 531000 },
  { estamento: 'Estomatólogos', cat: 'T', grupo: 'XVII', cargo: 'Estomatólogo General Integral', count: 8, baseCents: 481000 },
  { estamento: 'Enfermería Superior', cat: 'T', grupo: 'XV', cargo: 'Licenciado en Enfermería', count: 18, baseCents: 441000 },
  { estamento: 'Enfermeras Técnicas', cat: 'T', grupo: 'XII', cargo: 'Enfermero Técnico', count: 20, baseCents: 381000 },
  { estamento: 'Tecnólogos', cat: 'T', grupo: 'XIV', cargo: 'Tecnólogo de Laboratorio', count: 14, baseCents: 421000 },
  { estamento: 'Técnicos', cat: 'T', grupo: 'XI', cargo: 'Técnico en Farmacia', count: 14, baseCents: 361000 },
  { estamento: 'Operarios', cat: 'O', grupo: 'VIII', cargo: 'Operario de Mantenimiento', count: 10, baseCents: 311000 },
  { estamento: 'Servicios', cat: 'S', grupo: 'VI', cargo: 'Auxiliar de Limpieza Hospitalaria', count: 12, baseCents: 281000 },
  { estamento: 'Administrativos', cat: 'A', grupo: 'XII', cargo: 'Especialista en Recursos Humanos', count: 12, baseCents: 381000 },
];

export function computeWorkerTotalCents(fields: Record<string, number | string | boolean | null>, schema: SchemaColumn[]): number {
  let sum = 0;
  for (const col of schema) {
    if (col.sumsToTotal && col.fieldType === 'money') {
      const val = fields[col.key];
      if (typeof val === 'number' && Number.isFinite(val)) {
        sum += Math.round(val);
      }
    }
  }
  return sum;
}

function generateMonthWorkers(monthId: string, seedOffset: number, schema: SchemaColumn[]): WorkerRecord[] {
  const workers: WorkerRecord[] = [];
  let rowOrder = 1;
  let cardSeq = 1;

  for (const cfg of AREA_CONFIG) {
    for (let i = 0; i < cfg.count; i++) {
      const idx = rowOrder + seedOffset * 3;
      const fn = FIRST_NAMES[idx % FIRST_NAMES.length];
      const ln1 = LAST_NAMES[(idx * 7) % LAST_NAMES.length];
      const ln2 = LAST_NAMES[(idx * 13 + 3) % LAST_NAMES.length];
      const seq = String(rowOrder).padStart(3, '0');
      const ciPrefix = rowOrder % 5 === 0 ? '00' : '90';
      const ci = `${ciPrefix}0101${String(10000 + rowOrder * 17).slice(0, 5)}`;

      let vinculo: WorkerRecord['vinculo'] = 'Plantilla';
      if (rowOrder % 19 === 0) vinculo = 'Pluriempleo';
      else if (rowOrder % 23 === 0) vinculo = 'Contrato Determinado';
      else if (rowOrder % 29 === 0) vinculo = 'Misión';

      const plazaOcupada = !(rowOrder === 42 || rowOrder === 98 || rowOrder === 121);
      const isMissingCiDemo = monthId === 'm-2025-02' && rowOrder === 64;
      const enMision = vinculo === 'Misión';
      const esCuadro =
        (cfg.estamento === 'Médicos' && i < 2) ||
        (cfg.estamento === 'Enfermería Superior' && i === 0) ||
        (cfg.estamento === 'Administrativos' && i < 2);
      const certificadoMedico = rowOrder === 27 || rowOrder === 79;
      const licenciaMaternidad = rowOrder === 53;

      const antigAnios = (idx % 18) + 1;
      const salEscala = esCuadro ? 581000 : cfg.baseCents;
      const antiguedad = antigAnios * 12000;
      const condLab = cfg.cat === 'T' ? 45000 : cfg.cat === 'S' ? 30000 : 20000;
      const condEsp = cfg.estamento === 'Médicos' || cfg.estamento === 'Enfermería Superior' ? 60000 : 0;
      const sium = rowOrder % 11 === 0 ? 35000 : 0;
      const maestria = cfg.estamento === 'Médicos' && i % 3 === 0 ? 44000 : 0;
      const catDocente = cfg.estamento === 'Médicos' && i % 4 === 0 ? 32000 : 0;
      const asDoc = cfg.estamento === 'Enfermería Superior' && i % 5 === 0 ? 18000 : 0;
      const pacHosp = cfg.estamento === 'Médicos' || cfg.estamento === 'Enfermeras Técnicas' ? 25000 : 0;
      const guayabo = cfg.estamento === 'Servicios' ? 15000 : 0;

      const fields: Record<string, number | string | boolean | null> = {
        sal_escala: plazaOcupada ? salEscala : 0,
        antig_anios: plazaOcupada ? antigAnios : 0,
        antiguedad: plazaOcupada ? antiguedad : 0,
        antig_1: 0,
        antig_2: 0,
        antig_3: 0,
        antig_4: 0,
        cond_laborables: plazaOcupada ? condLab : 0,
        cond_especiales: plazaOcupada ? condEsp : 0,
        sium: plazaOcupada ? sium : 0,
        maestria: plazaOcupada ? maestria : 0,
        cat_docente: plazaOcupada ? catDocente : 0,
        prov_r: 0,
        prov_s: 0,
        as_doc: plazaOcupada ? asDoc : 0,
        pac_hosp: plazaOcupada ? pacHosp : 0,
        c_espc: 0,
        g_elec: 0,
        ptes_hosp_x: 0,
        guayabo: plazaOcupada ? guayabo : 0,
      };

      const total = computeWorkerTotalCents(fields, schema);
      let grupo = esCuadro ? 'XXI' : cfg.grupo;
      let excelTotal: number | null = total;
      if (monthId === 'm-2025-02') {
        if (rowOrder === 14) grupo = 'X1';
        if (rowOrder === 31) grupo = 'x';
        if (rowOrder === 18) excelTotal = total - 35000;
        if (rowOrder === 47) excelTotal = total - 18000;
        if (rowOrder === 73) excelTotal = total + 12000;
      }

      const idTarjeta = plazaOcupada ? cardSeq++ : null;

      workers.push({
        id: `${monthId}-w-${seq}`,
        monthId,
        rowOrder,
        idTarjeta,
        estamento: cfg.estamento,
        nombre: plazaOcupada ? `${fn} ${ln1} ${ln2}` : 'Vacante',
        categoria: esCuadro ? 'C' : cfg.cat,
        grupo,
        ci: plazaOcupada ? (isMissingCiDemo ? '' : ci) : '',
        plaza: vinculo === 'Pluriempleo' ? 'Pluriempleo' : 'Plantilla',
        cargo: cfg.estamento === 'Médicos' && i === 0 ? 'Director de Hospital' : cfg.cargo,
        vinculo,
        plazaOcupada,
        enMision,
        esCuadro,
        certificadoMedico: plazaOcupada && certificadoMedico,
        licenciaMaternidad: plazaOcupada && licenciaMaternidad,
        excelTotalCents: excelTotal,
        fields,
        calculatedTotalCents: total,
        updatedAt: '2025-02-15T10:00:00Z',
      });
      rowOrder++;
    }
  }

  if (monthId === 'm-2025-03') {
    workers.splice(5, 1);
    if (workers[10]) {
      workers[10].cargo = 'Jefe de Servicio Clínico';
      workers[10].fields.cond_especiales = 95000;
      workers[10].calculatedTotalCents = computeWorkerTotalCents(workers[10].fields, schema);
    }
    workers.push({
      id: `${monthId}-w-alta-1`,
      monthId,
      rowOrder: 200,
      idTarjeta: cardSeq++,
      estamento: 'Médicos',
      nombre: 'Dr. Nicolás Alta Simulada',
      categoria: 'T',
      grupo: 'XVII',
      ci: '94081255401',
      plaza: 'Plantilla',
      cargo: 'Médico Especialista I Grado',
      vinculo: 'Plantilla',
      plazaOcupada: true,
      enMision: false,
      esCuadro: false,
      certificadoMedico: false,
      licenciaMaternidad: false,
      excelTotalCents: null,
      fields: { sal_escala: 481000, antiguedad: 0, cond_laborables: 45000, cond_especiales: 60000 },
      calculatedTotalCents: 586000,
      updatedAt: '2025-03-02T09:00:00Z',
    });
    workers.push({
      id: `${monthId}-w-alta-2`,
      monthId,
      rowOrder: 201,
      idTarjeta: cardSeq++,
      estamento: 'Enfermería Superior',
      nombre: 'Lic. Valeria Nueva Ficticia',
      categoria: 'T',
      grupo: 'XV',
      ci: '96030977812',
      plaza: 'Contrato Determinado',
      cargo: 'Licenciado en Enfermería',
      vinculo: 'Contrato Determinado',
      plazaOcupada: true,
      enMision: false,
      esCuadro: false,
      certificadoMedico: false,
      licenciaMaternidad: false,
      excelTotalCents: null,
      fields: { sal_escala: 441000, antiguedad: 12000, cond_laborables: 45000 },
      calculatedTotalCents: 498000,
      updatedAt: '2025-03-03T11:30:00Z',
    });
  }

  return workers;
}

export function buildInitialWorkersMap(schema: SchemaColumn[]): Record<string, WorkerRecord[]> {
  return {
    'm-2025-01': generateMonthWorkers('m-2025-01', 0, schema),
    'm-2025-02': generateMonthWorkers('m-2025-02', 1, schema),
    'm-2025-03': generateMonthWorkers('m-2025-03', 1, schema),
  };
}

export function buildInitialAuditItems(workersMap: Record<string, WorkerRecord[]>): AuditItem[] {
  const items: AuditItem[] = [];
  const now = '2025-02-15T12:00:00Z';
  const feb = workersMap['m-2025-02'] ?? [];

  for (const w of feb) {
    if (w.plazaOcupada && !w.ci.trim()) {
      items.push({
        id: `aud-mci-${w.id}`,
        monthId: 'm-2025-02',
        workerId: w.id,
        workerName: w.nombre,
        ci: '',
        kind: 'missing_ci',
        severity: 'error',
        message: 'Plaza cubierta sin Carnet de Identidad (Sin CI).',
        fieldKey: 'ci',
        currentValue: '',
        suggestedValue: null,
        status: 'open',
        createdAt: now,
      });
    }
    if (w.grupo.toUpperCase() === 'X1' || w.grupo.toUpperCase() === 'X') {
      items.push({
        id: `aud-grp-${w.id}`,
        monthId: 'm-2025-02',
        workerId: w.id,
        workerName: w.nombre,
        ci: w.ci,
        kind: 'group_normalized',
        severity: 'warning',
        message: `Grupo '${w.grupo}' detectado en Excel. Se sugiere normalizar a 'XI'.`,
        fieldKey: 'grupo',
        currentValue: w.grupo,
        suggestedValue: 'XI',
        status: 'open',
        createdAt: now,
      });
    }
    if (w.excelTotalCents !== null && w.excelTotalCents !== w.calculatedTotalCents) {
      items.push({
        id: `aud-tot-${w.id}`,
        monthId: 'm-2025-02',
        workerId: w.id,
        workerName: w.nombre,
        ci: w.ci,
        kind: 'total_mismatch',
        severity: 'error',
        message: 'Total calculado (incluye columnas ocultas SIUM/A.S. DOC) no cuadra con la columna Z de Excel.',
        fieldKey: 'total_calculado',
        currentValue: `${(w.excelTotalCents / 100).toFixed(2)}`,
        suggestedValue: `${(w.calculatedTotalCents / 100).toFixed(2)}`,
        status: 'open',
        createdAt: now,
      });
    }
  }

  const sample = feb[25];
  if (sample) {
    items.push({
      id: 'aud-inv-money-1',
      monthId: 'm-2025-02',
      workerId: sample.id,
      workerName: sample.nombre,
      ci: sample.ci,
      kind: 'invalid_money',
      severity: 'error',
      message: 'Celda origen M27 contenía texto inválido "45O,00" (letra O). No se asignó cero silencioso.',
      fieldKey: 'cond_laborables',
      currentValue: '45O,00',
      suggestedValue: '450,00',
      status: 'open',
      createdAt: now,
    });
  }

  const sample2 = feb[61];
  if (sample2) {
    items.push({
      id: 'aud-dup-ci-1',
      monthId: 'm-2025-02',
      workerId: sample2.id,
      workerName: sample2.nombre,
      ci: sample2.ci,
      kind: 'duplicate_ci',
      severity: 'warning',
      message: 'Advertencia de revisión manual: coincidencia parcial con registro de pluriempleo en archivo histórico.',
      fieldKey: 'ci',
      currentValue: sample2.ci,
      suggestedValue: null,
      status: 'open',
      createdAt: now,
    });
  }

  return items;
}
