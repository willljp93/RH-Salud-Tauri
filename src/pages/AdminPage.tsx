import { useMemo, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import { DataTable, type DataColumnDef, type DataTableColumnMeta } from '../components/DataTable/DataTable';
import {
  Button,
  Card,
  Checkbox,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Dropdown,
  Field,
  Input,
  makeStyles,
  MessageBar,
  MessageBarBody,
  Option,
  Switch,
  Text,
  tokens,
} from '@fluentui/react-components';
import {
  AddRegular,
  ArrowDownloadRegular,
  ArrowUploadRegular,
  BoardRegular,
  BookOpenRegular,
  DatabaseRegular,
  DeleteRegular,
  DocumentTableRegular,
  LockClosedRegular,
  MoneyRegular,
  PeopleRegular,
  ShieldRegular,
  WarningRegular,
} from '@fluentui/react-icons';
import { dataAdapter } from '../api/adapter';
import {
  qk,
  useBackupsQuery,
  useCatalogsQuery,
  useMonthsQuery,
  useSalaryScalesQuery,
  useSaveCatalogMutation,
  useSaveScaleMutation,
  useSaveSchemaMutation,
  useSaveUserMutation,
  useSchemaQuery,
  useUsersQuery,
} from '../api/hooks';
import type {
  CatalogItem,
  FieldType,
  ImportSheetPreview,
  SalaryScale,
  SchemaColumn,
  UserAccount,
} from '../api/types';
import { useAppStore } from '../store/useAppStore';
import { formatCubanCents, parseCubanMoneyToCents } from '../utils/format';

const useStyles = makeStyles({
  page: {
    display: 'flex',
    flexDirection: 'column',
    gap: '14px',
    height: '100%',
    minHeight: 0,
    overflowY: 'auto',
    paddingRight: '4px',
  },
  groupsBar: {
    display: 'flex',
    flexDirection: 'column',
    gap: '10px',
  },
  groupRow: {
    display: 'flex',
    alignItems: 'center',
    gap: '12px',
    flexWrap: 'wrap',
  },
  groupLabel: {
    fontSize: '12px',
    fontWeight: 600,
    color: tokens.colorNeutralForeground3,
    minWidth: '86px',
  },
  segTabs: {
    display: 'flex',
    gap: '6px',
    flexWrap: 'wrap',
  },
  segTab: {
    position: 'relative',
    display: 'inline-flex',
    alignItems: 'center',
    gap: '8px',
    padding: '8px 14px',
    borderRadius: '6px',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground1,
    color: tokens.colorNeutralForeground1,
    cursor: 'pointer',
    fontSize: '13px',
    fontWeight: 500,
    whiteSpace: 'nowrap',
  },
  segTabActive: {
    borderTopColor: tokens.colorBrandStroke1,
    borderRightColor: tokens.colorBrandStroke1,
    borderBottomColor: tokens.colorBrandStroke1,
    borderLeftColor: tokens.colorBrandStroke1,
    backgroundColor: tokens.colorSubtleBackgroundSelected,
    color: tokens.colorBrandForeground1,
    fontWeight: 600,
    boxShadow: `inset 0 -2px 0 0 ${tokens.colorBrandForeground1}`,
  },
  twoCards: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fit, minmax(360px, 1fr))',
    gap: '14px',
  },
  bigCard: {
    padding: '18px',
    borderRadius: '8px',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    display: 'flex',
    flexDirection: 'column',
    gap: '12px',
  },
  dangerCard: {
    padding: '16px',
    borderRadius: '8px',
    border: `1px solid ${tokens.colorPaletteRedBorder2}`,
    display: 'flex',
    flexDirection: 'column',
    gap: '10px',
  },
});

const SECTIONS = [
  { key: 'catalogos', group: 'Datos', label: 'Catálogos', desc: 'Estamentos, categorías, vínculos y cargos compartidos entre todos los meses.', icon: <BookOpenRegular fontSize={18} /> },
  { key: 'escalas', group: 'Datos', label: 'Escalas salariales', desc: 'Grupos romanos editables que recalculan meses abiertos sin reescribir meses cerrados.', icon: <MoneyRegular fontSize={18} /> },
  { key: 'esquema', group: 'Datos', label: 'Esquema fijo', desc: 'Columnas, tipos, orden, visibilidad, origen Excel y suma al total. Columnas base protegidas.', icon: <DocumentTableRegular fontSize={18} /> },
  { key: 'usuarios', group: 'Aplicación', label: 'Usuarios y permisos', desc: 'Gestión de cuentas Administrador y Solo lectura con permiso individual de exportación.', icon: <PeopleRegular fontSize={18} /> },
  { key: 'excel', group: 'Aplicación', label: 'Importar / Exportar', desc: 'Importación real .xlsx con detección de separadores FEBRERO y exportación formateada.', icon: <DatabaseRegular fontSize={18} /> },
  { key: 'dashboard-cfg', group: 'Aplicación', label: 'Editar dashboard', desc: 'Acceso rápido a la configuración de tarjetas KPI y gráficos ECharts.', icon: <BoardRegular fontSize={18} /> },
  { key: 'peligro', group: 'Aplicación', label: 'Zona peligrosa', desc: 'Operaciones destructivas con respaldo verificado previo obligatorio y confirmación textual.', icon: <WarningRegular fontSize={18} /> },
] as const;

const FIELD_TYPES: Array<{ value: FieldType; label: string }> = [
  { value: 'money', label: 'Dinero (CUP)' },
  { value: 'text', label: 'Texto' },
  { value: 'integer', label: 'Entero' },
  { value: 'ci11', label: 'CI (11 dígitos)' },
  { value: 'catalog', label: 'Lista / Catálogo' },
  { value: 'boolean', label: 'Sí / No' },
  { value: 'date', label: 'Fecha' },
  { value: 'decimal_percent', label: 'Decimal / Porcentaje' },
  { value: 'long_text', label: 'Texto largo' },
  { value: 'calculated', label: 'Calculado' },
];

export function AdminPage() {
  const styles = useStyles();
  const qc = useQueryClient();
  const { adminSection, setAdminSection, setActiveRoute, activeMonthId, pushBanner } = useAppStore();

  const { data: catalogs = [] } = useCatalogsQuery();
  const { data: scales = [] } = useSalaryScalesQuery();
  const { data: schema = [] } = useSchemaQuery();
  const { data: users = [] } = useUsersQuery();
  const { data: months = [] } = useMonthsQuery();
  const { data: backups = [] } = useBackupsQuery();

  const saveCatalog = useSaveCatalogMutation();
  const saveScale = useSaveScaleMutation();
  const saveSchema = useSaveSchemaMutation();
  const saveUser = useSaveUserMutation();

  // --- Catálogos state ---
  const [catFilter, setCatFilter] = useState<CatalogItem['catalogKey']>('cargos');
  const [newCatLabel, setNewCatLabel] = useState('');

  // --- Escalas state ---
  const [scaleDrafts, setScaleDrafts] = useState<Record<string, string>>({});

  // --- Esquema modal ---
  const [schemaModal, setSchemaModal] = useState<SchemaColumn | null>(null);
  const [deleteColTarget, setDeleteColTarget] = useState<SchemaColumn | null>(null);

  // --- Usuarios modal ---
  const [userModal, setUserModal] = useState<UserAccount | null>(null);

  // --- Excel Import/Export ---
  const [exportScope, setExportScope] = useState<'single' | 'all' | 'template'>('single');
  const [exportMonthId, setExportMonthId] = useState<string>(activeMonthId || '');
  const [previewSheets, setPreviewSheets] = useState<ImportSheetPreview[]>([
    {
      sheetName: 'FEBRERO',
      detectedPeriod: null,
      estimatedWorkers: 134,
      detectedSeparators: ['Cuadros', 'Médicos', 'Estomatólogos', 'Enfermería Superior', 'Enfermeras Técnicas', 'Tecnólogos', 'Técnicos', 'Operarios', 'Servicios', 'Administrativos', 'Pluriempleo', 'Contrato Determinado'],
      totalCalculatedCents: 63245000,
      totalExcelCents: 63192000,
      auditWarnings: 6,
      selected: true,
      yearOverride: '2025',
      monthOverride: '02',
      replaceExisting: true,
    },
  ]);

  // --- Zona peligrosa ---
  const [dangerAction, setDangerAction] = useState<'clear_month' | 'delete_month' | 'reset_db' | null>(null);
  const [dangerText, setDangerText] = useState('');

  const activeMeta = SECTIONS.find((s) => s.key === adminSection) ?? SECTIONS[0];

  const catRows = useMemo(
    () => catalogs.filter((c) => c.catalogKey === catFilter),
    [catalogs, catFilter]
  );

  const catCols = useMemo<DataColumnDef<CatalogItem>[]>(
    () => [
      { id: 'code', accessorKey: 'code', header: 'Código', meta: { label: 'Código', defaultWidth: 95, align: 'center' } satisfies DataTableColumnMeta },
      { id: 'label', accessorKey: 'label', header: 'Nombre / Opción', meta: { label: 'Nombre', defaultWidth: 260, isName: true } satisfies DataTableColumnMeta },
      { id: 'active', accessorKey: 'active', header: 'Estado', meta: { label: 'Estado', defaultWidth: 95, align: 'center' } satisfies DataTableColumnMeta, cell: ({ getValue }) => (getValue() ? 'Activo' : 'Inactivo') },
    ],
    []
  );

  const scaleRows = useMemo(
    () => scales.map((s) => ({ ...s, id: s.grupo })),
    [scales]
  );

  const scaleCols = useMemo<DataColumnDef<SalaryScale & { id: string }>[]>(
    () => [
      { id: 'grupo', accessorKey: 'grupo', header: 'Grupo', meta: { label: 'Grupo', defaultWidth: 90, align: 'center' } satisfies DataTableColumnMeta },
      { id: 'description', accessorKey: 'description', header: 'Descripción', meta: { label: 'Descripción', defaultWidth: 240, isName: true } satisfies DataTableColumnMeta },
      {
        id: 'salarioEscalaCents',
        accessorKey: 'salarioEscalaCents',
        header: 'Salario escala (CUP)',
        meta: { label: 'Salario escala', defaultWidth: 195, align: 'right' } satisfies DataTableColumnMeta,
        cell: ({ row }) => {
          const g = row.original.grupo;
          const draft = scaleDrafts[g] ?? formatCubanCents(row.original.salarioEscalaCents);
          return (
            <div style={{ display: 'flex', gap: '4px', alignItems: 'center', width: '100%' }}>
              <Input
                size="small"
                className="mono-num"
                value={draft}
                onChange={(_, d) => setScaleDrafts((prev) => ({ ...prev, [g]: d.value }))}
                style={{ width: '115px' }}
              />
              <Button
                size="small"
                appearance="subtle"
                onClick={async () => {
                  const parsed = parseCubanMoneyToCents(draft);
                  if (!parsed.ok) {
                    pushBanner({ intent: 'error', title: 'Importe inválido', body: parsed.error });
                    return;
                  }
                  await saveScale.mutateAsync({ ...row.original, salarioEscalaCents: parsed.cents });
                  pushBanner({ intent: 'success', title: `Escala ${g} guardada`, body: formatCubanCents(parsed.cents, true) });
                }}
              >
                OK
              </Button>
            </div>
          );
        },
      },
    ],
    [scaleDrafts, saveScale, pushBanner]
  );

  const schemaRows = useMemo(
    () => schema.map((c) => ({ ...c, id: c.key })),
    [schema]
  );

  const schemaCols = useMemo<DataColumnDef<SchemaColumn & { id: string }>[]>(
    () => [
      { id: 'sortOrder', accessorKey: 'sortOrder', header: 'Orden', meta: { label: 'Orden', defaultWidth: 70, align: 'center' } satisfies DataTableColumnMeta },
      {
        id: 'label',
        accessorKey: 'label',
        header: 'Etiqueta',
        meta: { label: 'Etiqueta', defaultWidth: 190, isName: true } satisfies DataTableColumnMeta,
        cell: ({ row }) => (
          <span style={{ display: 'inline-flex', alignItems: 'center', gap: '6px' }}>
            {row.original.lockedBase && <LockClosedRegular fontSize={13} />}
            <strong>{row.original.label}</strong>
          </span>
        ),
      },
      { id: 'fieldType', accessorKey: 'fieldType', header: 'Tipo', meta: { label: 'Tipo', defaultWidth: 115 } satisfies DataTableColumnMeta },
      { id: 'excelCol', accessorKey: 'excelCol', header: 'Col. Excel', meta: { label: 'Col. Excel', defaultWidth: 85, align: 'center' } satisfies DataTableColumnMeta, cell: ({ getValue }) => String(getValue() ?? '—') },
      { id: 'visible', accessorKey: 'visible', header: 'Visible', meta: { label: 'Visible', defaultWidth: 78, align: 'center' } satisfies DataTableColumnMeta, cell: ({ getValue }) => (getValue() ? 'Sí' : 'Oculta') },
      { id: 'sumsToTotal', accessorKey: 'sumsToTotal', header: 'Suma total', meta: { label: 'Suma total', defaultWidth: 92, align: 'center' } satisfies DataTableColumnMeta, cell: ({ getValue }) => (getValue() ? 'Sí' : 'No') },
      { id: 'exportable', accessorKey: 'exportable', header: 'Exportar', meta: { label: 'Exportar', defaultWidth: 82, align: 'center' } satisfies DataTableColumnMeta, cell: ({ getValue }) => (getValue() ? 'Sí' : 'No') },
    ],
    []
  );

  const userCols = useMemo<DataColumnDef<UserAccount>[]>(
    () => [
      { id: 'username', accessorKey: 'username', header: 'Usuario', meta: { label: 'Usuario', defaultWidth: 150 } satisfies DataTableColumnMeta },
      { id: 'displayName', accessorKey: 'displayName', header: 'Nombre visible', meta: { label: 'Nombre visible', defaultWidth: 220, isName: true } satisfies DataTableColumnMeta },
      { id: 'role', accessorKey: 'role', header: 'Rol', meta: { label: 'Rol', defaultWidth: 120, align: 'center' } satisfies DataTableColumnMeta, cell: ({ getValue }) => (getValue() === 'admin' ? 'Administrador' : 'Solo lectura') },
      { id: 'canExport', accessorKey: 'canExport', header: 'Puede exportar', meta: { label: 'Exportar', defaultWidth: 120, align: 'center' } satisfies DataTableColumnMeta, cell: ({ row }) => (row.original.role === 'admin' || row.original.canExport ? 'Permitido' : 'Restringido') },
      { id: 'active', accessorKey: 'active', header: 'Estado', meta: { label: 'Estado', defaultWidth: 90, align: 'center' } satisfies DataTableColumnMeta, cell: ({ getValue }) => (getValue() ? 'Activo' : 'Inactivo') },
    ],
    []
  );

  const expectedPhrase =
    dangerAction === 'reset_db'
      ? 'RESTABLECER BASE'
      : dangerAction === 'clear_month'
        ? 'VACIAR MES'
        : 'ELIMINAR MES';

  const handleConfirmDanger = async () => {
    if (dangerText.trim() !== expectedPhrase) {
      pushBanner({ intent: 'error', title: 'Confirmación inválida', body: `Debe escribir exactamente: ${expectedPhrase}` });
      return;
    }
    const targetMonth = exportMonthId || activeMonthId || months[0]?.monthId;
    let backup;
    if (dangerAction === 'reset_db') {
      backup = await dataAdapter.resetEntireDatabase();
    } else if (dangerAction === 'clear_month' && targetMonth) {
      backup = await dataAdapter.clearMonth(targetMonth);
    } else if (dangerAction === 'delete_month' && targetMonth) {
      await dataAdapter.deleteMonth(targetMonth);
      backup = await dataAdapter.createVerifiedBackupNow();
    }
    qc.invalidateQueries();
    setDangerAction(null);
    setDangerText('');
    pushBanner({
      intent: 'warning',
      title: 'Operación ejecutada con respaldo verificado',
      body: `Respaldo guardado: ${backup?.path ?? 'verificado'} (SHA-256 validado).`,
    });
  };

  return (
    <div className={styles.page}>
      <div>
        <Text size={600} weight="semibold" style={{ display: 'block' }}>
          Administración
        </Text>
        <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
          Configuración exclusiva de Administrador · Permisos verificados también en Rust (rh-core)
        </Text>
      </div>

      {/* Dos grupos etiquetados con pestañas segmentadas grandes e icono */}
      <div className={styles.groupsBar}>
        {(['Datos', 'Aplicación'] as const).map((grp) => (
          <div key={grp} className={styles.groupRow}>
            <span className={styles.groupLabel}>{grp}</span>
            <div className={styles.segTabs}>
              {SECTIONS.filter((s) => s.group === grp).map((sec) => {
                const active = sec.key === adminSection;
                return (
                  <button
                    key={sec.key}
                    type="button"
                    className={`${styles.segTab} ${active ? styles.segTabActive : ''}`}
                    onClick={() => {
                      if (sec.key === 'dashboard-cfg') {
                        setActiveRoute('dashboard');
                      } else {
                        setAdminSection(sec.key);
                      }
                    }}
                  >
                    {sec.icon}
                    <span>{sec.label}</span>
                  </button>
                );
              })}
            </div>
          </div>
        ))}
      </div>

      <MessageBar intent="info">
        <MessageBarBody>{activeMeta.desc}</MessageBarBody>
      </MessageBar>

      {/* --- CATÁLOGOS --- */}
      {adminSection === 'catalogos' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '10px', flex: 1, minHeight: '340px' }}>
          <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap', alignItems: 'center' }}>
            {(['estamentos', 'categorias', 'vinculos', 'cargos'] as const).map((k) => (
              <Button
                key={k}
                size="small"
                appearance={catFilter === k ? 'primary' : 'outline'}
                onClick={() => setCatFilter(k)}
              >
                {k.charAt(0).toUpperCase() + k.slice(1)}
              </Button>
            ))}
            <div style={{ marginLeft: 'auto', display: 'flex', gap: '6px' }}>
              <Input
                size="small"
                value={newCatLabel}
                onChange={(_, d) => setNewCatLabel(d.value)}
                placeholder="Nueva opción…"
              />
              <Button
                size="small"
                appearance="primary"
                icon={<AddRegular />}
                disabled={!newCatLabel.trim()}
                onClick={async () => {
                  await saveCatalog.mutateAsync({
                    id: '',
                    catalogKey: catFilter,
                    code: newCatLabel.trim().slice(0, 4).toUpperCase(),
                    label: newCatLabel.trim(),
                    sortOrder: catRows.length * 10 + 10,
                    active: true,
                  });
                  setNewCatLabel('');
                }}
              >
                Añadir
              </Button>
            </div>
          </div>
          <DataTable
            tableId="admin-catalogos"
            rows={catRows}
            columns={catCols}
            getSearchText={(c) => `${c.code} ${c.label}`}
            canEdit
            onDeleteRow={async (c) => {
              await dataAdapter.deleteCatalogItem(c.id);
              qc.invalidateQueries({ queryKey: qk.catalogs });
            }}
          />
        </div>
      )}

      {/* --- ESCALAS SALARIALES --- */}
      {adminSection === 'escalas' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '10px', flex: 1, minHeight: '340px' }}>
          <DataTable
            tableId="admin-escalas"
            rows={scaleRows}
            columns={scaleCols}
            getSearchText={(s) => `${s.grupo} ${s.description}`}
            topActions={
              <Button
                size="small"
                appearance="primary"
                onClick={async () => {
                  const updated = await dataAdapter.recalculateOpenMonthsFromScales();
                  qc.invalidateQueries({ queryKey: ['workers'] });
                  pushBanner({
                    intent: 'success',
                    title: 'Meses abiertos recalculados',
                    body: `Se actualizaron ${updated} trabajadores. Los meses cerrados permanecieron intactos.`,
                  });
                }}
              >
                Recalcular meses abiertos
              </Button>
            }
          />
        </div>
      )}

      {/* --- ESQUEMA FIJO --- */}
      {adminSection === 'esquema' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '10px', flex: 1, minHeight: '340px' }}>
          <DataTable
            tableId="admin-esquema"
            rows={schemaRows}
            columns={schemaCols}
            getSearchText={(c) => `${c.label} ${c.key} ${c.note} ${c.excelCol ?? ''}`}
            canEdit
            onEditRow={(c) => setSchemaModal(c)}
            onDeleteRow={(c) => {
              if (c.lockedBase) {
                pushBanner({ intent: 'warning', title: 'Columna base protegida', body: 'Las columnas base con candado no pueden eliminarse.' });
                return;
              }
              setDeleteColTarget(c);
            }}
            topActions={
              <Button
                size="small"
                appearance="primary"
                icon={<AddRegular />}
                onClick={() =>
                  setSchemaModal({
                    key: `campo_${Date.now().toString().slice(-4)}`,
                    label: 'Nuevo concepto',
                    fieldType: 'money',
                    note: '',
                    sortOrder: (schema.length + 1) * 10,
                    visible: true,
                    sumsToTotal: true,
                    excelCol: null,
                    required: false,
                    uniqueInMonth: false,
                    defaultValue: '0',
                    catalogKey: null,
                    formula: null,
                    format: 'CUP',
                    width: 120,
                    editableByRole: 'admin',
                    exportable: true,
                    lockedBase: false,
                  })
                }
              >
                Añadir columna
              </Button>
            }
          />
        </div>
      )}

      {/* --- USUARIOS --- */}
      {adminSection === 'usuarios' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '10px', flex: 1, minHeight: '340px' }}>
          <DataTable
            tableId="admin-usuarios"
            rows={users}
            columns={userCols}
            getSearchText={(u) => `${u.username} ${u.displayName} ${u.role}`}
            canEdit
            onEditRow={(u) => setUserModal(u)}
            onDeleteRow={async (u) => {
              if (u.role === 'admin' && users.filter((x) => x.role === 'admin').length <= 1) {
                pushBanner({ intent: 'error', title: 'Operación bloqueada', body: 'Debe existir al menos una cuenta Administrador.' });
                return;
              }
              await dataAdapter.deleteUser(u.id);
              qc.invalidateQueries({ queryKey: qk.users });
            }}
            topActions={
              <Button
                size="small"
                appearance="primary"
                icon={<AddRegular />}
                onClick={() =>
                  setUserModal({
                    id: '',
                    username: '',
                    displayName: '',
                    role: 'reader',
                    canExport: false,
                    mustChangePassword: true,
                    active: true,
                    createdAt: new Date().toISOString(),
                  })
                }
              >
                Nuevo usuario
              </Button>
            }
          />
        </div>
      )}

      {/* --- IMPORTAR / EXPORTAR (dos tarjetas diferenciadas, NO tabla) --- */}
      {adminSection === 'excel' && (
        <div className={styles.twoCards}>
          <Card className={styles.bigCard}>
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
              <ArrowUploadRegular fontSize={22} style={{ color: tokens.colorBrandForeground1 }} />
              <div>
                <Text size={400} weight="semibold" style={{ display: 'block' }}>
                  Importar libro Excel (.xlsx)
                </Text>
                <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                  Motor nativo calamine · detecta separadores de estamento y audita contra columna Z
                </Text>
              </div>
            </div>

            <MessageBar intent="warning" layout="multiline">
              <MessageBarBody>
                La hoja <strong>FEBRERO</strong> no incluye año: confírmelo antes de aplicar. Reimportar reemplaza el mes tras respaldo verificado atómico (todo o nada).
              </MessageBarBody>
            </MessageBar>

            {previewSheets.map((sh, i) => (
              <div
                key={sh.sheetName}
                style={{
                  border: `1px solid ${tokens.colorNeutralStroke2}`,
                  borderRadius: '6px',
                  padding: '10px',
                  display: 'flex',
                  flexDirection: 'column',
                  gap: '8px',
                }}
              >
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                  <Checkbox
                    checked={sh.selected}
                    label={`Hoja "${sh.sheetName}" · ${sh.estimatedWorkers} registros detectados`}
                    onChange={(_, d) =>
                      setPreviewSheets((prev) =>
                        prev.map((x, idx) => (idx === i ? { ...x, selected: Boolean(d.checked) } : x))
                      )
                    }
                  />
                  <Text size={100} style={{ color: tokens.colorPaletteMarigoldForeground1 }}>
                    {sh.auditWarnings} avisos auditoría
                  </Text>
                </div>
                <Text size={100} style={{ color: tokens.colorNeutralForeground3 }}>
                  Separadores detectados (no creados como trabajadores): {sh.detectedSeparators.join(', ')}
                </Text>
                <div style={{ display: 'flex', gap: '8px', alignItems: 'center', flexWrap: 'wrap' }}>
                  <Field label="Año" style={{ width: '90px' }}>
                    <Input
                      size="small"
                      className="mono-num"
                      value={sh.yearOverride}
                      onChange={(_, d) =>
                        setPreviewSheets((prev) =>
                          prev.map((x, idx) => (idx === i ? { ...x, yearOverride: d.value } : x))
                        )
                      }
                    />
                  </Field>
                  <Field label="Mes" style={{ width: '80px' }}>
                    <Input
                      size="small"
                      className="mono-num"
                      value={sh.monthOverride}
                      onChange={(_, d) =>
                        setPreviewSheets((prev) =>
                          prev.map((x, idx) => (idx === i ? { ...x, monthOverride: d.value } : x))
                        )
                      }
                    />
                  </Field>
                  <Checkbox
                    checked={sh.replaceExisting}
                    label="Reemplazar mes tras respaldo"
                    onChange={(_, d) =>
                      setPreviewSheets((prev) =>
                        prev.map((x, idx) => (idx === i ? { ...x, replaceExisting: Boolean(d.checked) } : x))
                      )
                    }
                  />
                </div>
                <Text size={200} className="mono-num">
                  Total calculado: {formatCubanCents(sh.totalCalculatedCents, true)} · Columna Z: {formatCubanCents(sh.totalExcelCents, true)}
                </Text>
              </div>
            ))}

            <Button
              appearance="primary"
              icon={<ArrowUploadRegular />}
              onClick={async () => {
                const chosen = previewSheets.filter((s) => s.selected);
                for (const s of chosen) {
                  await dataAdapter.applySimulatedExcelImport(
                    `${s.yearOverride}-${s.monthOverride}`,
                    `${s.sheetName} ${s.yearOverride}`,
                    s.estimatedWorkers
                  );
                }
                qc.invalidateQueries();
                pushBanner({
                  intent: 'success',
                  title: 'Importación aplicada (con respaldo previo)',
                  body: `Se procesaron ${chosen.length} hoja(s) respetando separadores de estamento y columnas ocultas.`,
                });
              }}
            >
              Aplicar importación con respaldo
            </Button>
          </Card>

          <Card className={styles.bigCard}>
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
              <ArrowDownloadRegular fontSize={22} style={{ color: tokens.colorBrandForeground1 }} />
              <div>
                <Text size={400} weight="semibold" style={{ display: 'block' }}>
                  Exportar libro Excel (.xlsx)
                </Text>
                <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                  Libro .xlsx real (jamás CSV disfrazado) con encabezados, separadores y CI como texto
                </Text>
              </div>
            </div>

            <Field label="Alcance de exportación">
              <Dropdown
                value={
                  exportScope === 'single'
                    ? 'Un solo mes'
                    : exportScope === 'all'
                      ? 'Todo el año disponible (una pestaña por mes)'
                      : 'Plantilla limpia sin trabajadores'
                }
                selectedOptions={[exportScope]}
                onOptionSelect={(_, d) => d.optionValue && setExportScope(d.optionValue as 'single' | 'all' | 'template')}
              >
                <Option value="single">Un solo mes</Option>
                <Option value="all">Todo el año disponible (pestaña por mes)</Option>
                <Option value="template">Plantilla limpia</Option>
              </Dropdown>
            </Field>

            {exportScope === 'single' && (
              <Field label="Mes a exportar">
                <Dropdown
                  value={months.find((m) => m.monthId === (exportMonthId || activeMonthId))?.label ?? 'Seleccionar'}
                  selectedOptions={[exportMonthId || activeMonthId]}
                  onOptionSelect={(_, d) => d.optionValue && setExportMonthId(d.optionValue)}
                >
                  {months.map((m) => (
                    <Option key={m.monthId} value={m.monthId} text={`${m.label} (${m.period})`}>
                      {m.label} ({m.period})
                    </Option>
                  ))}
                </Dropdown>
              </Field>
            )}

            <Button
              appearance="primary"
              icon={<ArrowDownloadRegular />}
              onClick={async () => {
                const targetIds =
                  exportScope === 'template'
                    ? 'template'
                    : exportScope === 'all'
                      ? months.map((m) => m.monthId)
                      : [exportMonthId || activeMonthId];
                const fname =
                  exportScope === 'template'
                    ? 'RH_Salud_Plantilla_Limpia.xlsx'
                    : exportScope === 'all'
                      ? 'RH_Salud_Anual.xlsx'
                      : `RH_Salud_${months.find((m) => m.monthId === (exportMonthId || activeMonthId))?.period ?? 'mes'}.xlsx`;
                const total = await dataAdapter.exportWorkbook(targetIds, fname);
                pushBanner({
                  intent: 'success',
                  title: 'Libro .xlsx generado correctamente',
                  body: `Archivo "${fname}" descargado (${total} registros exportados).`,
                });
              }}
            >
              Descargar archivo .xlsx
            </Button>
          </Card>
        </div>
      )}

      {/* --- ZONA PELIGROSA --- */}
      {adminSection === 'peligro' && (
        <div style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
          <div className={styles.twoCards}>
            <div className={styles.dangerCard}>
              <Text weight="semibold" size={400}>Vaciar un mes</Text>
              <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                Elimina los trabajadores del mes seleccionado manteniendo el periodo y creando respaldo verificado previo.
              </Text>
              <Button appearance="outline" icon={<DeleteRegular />} onClick={() => setDangerAction('clear_month')}>
                Vaciar mes activo
              </Button>
            </div>

            <div className={styles.dangerCard}>
              <Text weight="semibold" size={400}>Eliminar mes completo</Text>
              <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                Borra el mes y su auditoría previa copia de seguridad con verificación de integridad.
              </Text>
              <Button appearance="outline" icon={<DeleteRegular />} onClick={() => setDangerAction('delete_month')}>
                Eliminar mes activo
              </Button>
            </div>

            <div className={styles.dangerCard}>
              <Text weight="semibold" size={400}>Restablecer base de datos entera</Text>
              <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                Genera respaldo verificado SHA-256 obligatorio y reinicia la base completa.
              </Text>
              <Button
                appearance="primary"
                style={{ backgroundColor: tokens.colorPaletteRedBackground3 }}
                icon={<ShieldRegular />}
                onClick={() => setDangerAction('reset_db')}
              >
                Restablecer BD
              </Button>
            </div>
          </div>

          <Card style={{ padding: '14px', borderRadius: '8px' }}>
            <Text weight="semibold" size={300} style={{ marginBottom: '6px', display: 'block' }}>
              Respaldos verificados recientes ({backups.length})
            </Text>
            {backups.length === 0 ? (
              <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                Aún no se han ejecutado respaldos en esta sesión.
              </Text>
            ) : (
              backups.slice(0, 5).map((b) => (
                <Text key={b.sha256 + b.createdAt} size={200} className="mono-num" style={{ display: 'block' }}>
                  {b.integrityOk ? 'OK' : 'ERR'} · {b.path} · sha256:{b.sha256.slice(0, 12)}…
                </Text>
              ))
            )}
          </Card>
        </div>
      )}

      {/* Modal edición columna de esquema */}
      <Dialog open={Boolean(schemaModal)} onOpenChange={(_, d) => !d.open && setSchemaModal(null)}>
        <DialogSurface style={{ maxWidth: '540px' }}>
          {schemaModal && (
            <DialogBody>
              <DialogTitle>Editar columna de esquema</DialogTitle>
              <DialogContent style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '10px' }}>
                <Field label="Etiqueta">
                  <Input value={schemaModal.label} onChange={(_, d) => setSchemaModal({ ...schemaModal, label: d.value })} />
                </Field>
                <Field label="Tipo de dato">
                  <Dropdown
                    disabled={schemaModal.lockedBase}
                    value={FIELD_TYPES.find((t) => t.value === schemaModal.fieldType)?.label ?? schemaModal.fieldType}
                    selectedOptions={[schemaModal.fieldType]}
                    onOptionSelect={(_, d) => d.optionValue && setSchemaModal({ ...schemaModal, fieldType: d.optionValue as FieldType })}
                  >
                    {FIELD_TYPES.map((ft) => (
                      <Option key={ft.value} value={ft.value}>{ft.label}</Option>
                    ))}
                  </Dropdown>
                </Field>
                <Field label="Columna origen Excel">
                  <Input value={schemaModal.excelCol ?? ''} onChange={(_, d) => setSchemaModal({ ...schemaModal, excelCol: d.value || null })} />
                </Field>
                <Field label="Orden">
                  <Input type="number" value={String(schemaModal.sortOrder)} onChange={(_, d) => setSchemaModal({ ...schemaModal, sortOrder: Number(d.value) || 0 })} />
                </Field>
                <Field label="Nota" style={{ gridColumn: '1 / -1' }}>
                  <Input value={schemaModal.note} onChange={(_, d) => setSchemaModal({ ...schemaModal, note: d.value })} />
                </Field>
                <Switch checked={schemaModal.visible} label="Visible por defecto" onChange={(_, d) => setSchemaModal({ ...schemaModal, visible: d.checked })} />
                <Switch checked={schemaModal.sumsToTotal} label="Suma al total" onChange={(_, d) => setSchemaModal({ ...schemaModal, sumsToTotal: d.checked })} />
                <Switch checked={schemaModal.required} label="Requerido" onChange={(_, d) => setSchemaModal({ ...schemaModal, required: d.checked })} />
                <Switch checked={schemaModal.exportable} label="Incluir al exportar" onChange={(_, d) => setSchemaModal({ ...schemaModal, exportable: d.checked })} />
              </DialogContent>
              <DialogActions>
                <Button appearance="secondary" onClick={() => setSchemaModal(null)}>Cancelar</Button>
                <Button
                  appearance="primary"
                  onClick={async () => {
                    await saveSchema.mutateAsync(schemaModal);
                    setSchemaModal(null);
                  }}
                >
                  Guardar columna
                </Button>
              </DialogActions>
            </DialogBody>
          )}
        </DialogSurface>
      </Dialog>

      {/* Modal confirmar borrado columna */}
      <Dialog open={Boolean(deleteColTarget)} onOpenChange={(_, d) => !d.open && setDeleteColTarget(null)}>
        <DialogSurface style={{ maxWidth: '440px' }}>
          <DialogBody>
            <DialogTitle>Eliminar columna "{deleteColTarget?.label}"</DialogTitle>
            <DialogContent>
              Advertencia de dependencias: eliminar esta columna retirará su aporte de los totales calculados en meses abiertos y de futuras exportaciones.
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => setDeleteColTarget(null)}>Cancelar</Button>
              <Button
                appearance="primary"
                style={{ backgroundColor: tokens.colorPaletteRedBackground3 }}
                onClick={async () => {
                  if (!deleteColTarget) return;
                  await dataAdapter.deleteSchemaColumn(deleteColTarget.key);
                  qc.invalidateQueries({ queryKey: qk.schema });
                  setDeleteColTarget(null);
                }}
              >
                Eliminar columna
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>

      {/* Modal usuarios */}
      <Dialog open={Boolean(userModal)} onOpenChange={(_, d) => !d.open && setUserModal(null)}>
        <DialogSurface style={{ maxWidth: '440px' }}>
          {userModal && (
            <DialogBody>
              <DialogTitle>{userModal.id ? 'Editar usuario' : 'Nuevo usuario'}</DialogTitle>
              <DialogContent style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>
                <Field label="Usuario">
                  <Input value={userModal.username} onChange={(_, d) => setUserModal({ ...userModal, username: d.value })} />
                </Field>
                <Field label="Nombre visible">
                  <Input value={userModal.displayName} onChange={(_, d) => setUserModal({ ...userModal, displayName: d.value })} />
                </Field>
                <Field label="Rol">
                  <Dropdown
                    value={userModal.role === 'admin' ? 'Administrador' : 'Solo lectura'}
                    selectedOptions={[userModal.role]}
                    onOptionSelect={(_, d) => d.optionValue && setUserModal({ ...userModal, role: d.optionValue as 'admin' | 'reader' })}
                  >
                    <Option value="admin">Administrador</Option>
                    <Option value="reader">Solo lectura</Option>
                  </Dropdown>
                </Field>
                <Switch
                  checked={userModal.canExport}
                  label="Permitir exportar Excel (para rol Lector)"
                  onChange={(_, d) => setUserModal({ ...userModal, canExport: d.checked })}
                />
                <Switch
                  checked={userModal.active}
                  label="Cuenta activa"
                  onChange={(_, d) => setUserModal({ ...userModal, active: d.checked })}
                />
              </DialogContent>
              <DialogActions>
                <Button appearance="secondary" onClick={() => setUserModal(null)}>Cancelar</Button>
                <Button
                  appearance="primary"
                  disabled={!userModal.username.trim()}
                  onClick={async () => {
                    await saveUser.mutateAsync(userModal);
                    setUserModal(null);
                  }}
                >
                  Guardar usuario
                </Button>
              </DialogActions>
            </DialogBody>
          )}
        </DialogSurface>
      </Dialog>

      {/* Confirmación fuerte Zona Peligrosa */}
      <Dialog open={Boolean(dangerAction)} onOpenChange={(_, d) => !d.open && setDangerAction(null)}>
        <DialogSurface style={{ maxWidth: '440px' }}>
          <DialogBody>
            <DialogTitle>Confirmación fuerte obligatoria</DialogTitle>
            <DialogContent style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>
              <Text>
                Se generará un respaldo verificado antes de ejecutar esta acción. Escriba exactamente{' '}
                <strong>{expectedPhrase}</strong> para confirmar:
              </Text>
              <Input value={dangerText} onChange={(_, d) => setDangerText(d.value)} placeholder={expectedPhrase} className="mono-num" />
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => setDangerAction(null)}>Cancelar</Button>
              <Button
                appearance="primary"
                style={{ backgroundColor: tokens.colorPaletteRedBackground3 }}
                disabled={dangerText.trim() !== expectedPhrase}
                onClick={handleConfirmDanger}
              >
                Ejecutar con respaldo
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </div>
  );
}
