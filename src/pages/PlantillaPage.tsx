import { useMemo, useState } from 'react';
import type { SortingState } from '@tanstack/react-table';
import {
  Badge,
  Button,
  Checkbox,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Divider,
  Dropdown,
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
  ChevronLeftRegular,
  ChevronRightRegular,
  DeleteRegular,
  DismissRegular,
} from '@fluentui/react-icons';
import { DataTable, type DataColumnDef, type DataTableColumnMeta } from '../components/DataTable/DataTable';
import { WorkerModal } from '../components/WorkerModal';
import { dataAdapter } from '../api/adapter';
import {
  useAuditQuery,
  useCatalogsQuery,
  useDeleteWorkersMutation,
  useMonthsQuery,
  useSalaryScalesQuery,
  useSaveCatalogMutation,
  useSaveWorkerMutation,
  useSchemaQuery,
  useWorkersPageQuery,
} from '../api/hooks';
import type {
  CatalogItem,
  IndicatorDisplayMode,
  IndicatorKey,
  WorkerQuery,
  WorkerRecord,
} from '../api/types';
import {
  DEFAULT_INDICATOR_DISPLAY,
  DEFAULT_TABLE_PREFS,
  INDICATOR_META,
  useAppStore,
} from '../store/useAppStore';
import { formatCubanCents, formatIntegerLocale } from '../utils/format';

const useStyles = makeStyles({
  page: {
    display: 'flex',
    flexDirection: 'column',
    gap: '10px',
    height: '100%',
    minHeight: 0,
  },
  header: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '12px',
    flexWrap: 'wrap',
  },
  indicatorRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '6px',
    padding: '2px 0',
  },
  indicatorModeBtns: {
    display: 'inline-flex',
    gap: '2px',
    flexShrink: 0,
  },
});

const GROUP_BY_OPTIONS = [
  { value: 'estamento', label: 'Agrupar: Área' },
  { value: 'categoria', label: 'Agrupar: Categoría' },
  { value: 'grupo', label: 'Agrupar: Grupo' },
  { value: 'cargo', label: 'Agrupar: Cargo' },
  { value: 'plaza', label: 'Agrupar: Plaza' },
  { value: 'vinculo', label: 'Agrupar: Vínculo' },
  { value: 'none', label: 'Sin agrupar' },
];

const INDICATOR_COLOR: Record<
  IndicatorKey,
  'brand' | 'informative' | 'warning' | 'danger' | 'important' | 'subtle' | 'severe'
> = {
  cuadro: 'brand',
  mision: 'informative',
  pluriempleo: 'important',
  certificado_medico: 'warning',
  licencia_maternidad: 'severe',
  contrato_determinado: 'informative',
  vacante: 'subtle',
  sin_ci: 'danger',
  auditoria: 'danger',
};

function isIndicatorActive(
  key: IndicatorKey,
  w: WorkerRecord,
  openAuditWorkerIds: Set<string>
): boolean {
  switch (key) {
    case 'cuadro':
      return w.esCuadro;
    case 'mision':
      return w.enMision || w.vinculo === 'Misión';
    case 'pluriempleo':
      return w.vinculo === 'Pluriempleo';
    case 'certificado_medico':
      return w.certificadoMedico;
    case 'licencia_maternidad':
      return w.licenciaMaternidad;
    case 'contrato_determinado':
      return w.vinculo === 'Contrato Determinado';
    case 'vacante':
      return !w.plazaOcupada;
    case 'sin_ci':
      return w.plazaOcupada && !w.ci.trim();
    case 'auditoria':
      return openAuditWorkerIds.has(w.id);
    default:
      return false;
  }
}

const INDICATOR_GOVERNED_SCHEMA_KEYS = new Set([
  'es_cuadro',
  'certificado_medico',
  'licencia_maternidad',
]);

const PAGE_SIZE = 200;

export function PlantillaPage() {
  const styles = useStyles();
  const {
    sessionUser,
    activeMonthId,
    setActiveMonthId,
    tablePrefs,
    updateTablePrefs,
    zebraRows,
    setZebraRows,
    plantillaQuickFilter,
    setPlantillaQuickFilter,
    pushBanner,
  } = useAppStore();

  const isAdmin = sessionUser?.role === 'admin';
  const canExport = isAdmin || Boolean(sessionUser?.canExport);
  const rawPrefs = tablePrefs.plantilla;
  const prefs = useMemo(
    () => ({
      ...DEFAULT_TABLE_PREFS,
      ...rawPrefs,
      indicatorDisplay: {
        ...DEFAULT_INDICATOR_DISPLAY,
        ...(rawPrefs?.indicatorDisplay ?? {}),
      },
    }),
    [rawPrefs]
  );

  const { data: months = [] } = useMonthsQuery();
  const currentMonthId = months.some((m) => m.monthId === activeMonthId)
    ? activeMonthId
    : months[0]?.monthId ?? '';
  const activeMonth = months.find((m) => m.monthId === currentMonthId);

  const [searchText, setSearchText] = useState('');
  const [page, setPage] = useState(1);
  const [sorting, setSorting] = useState<SortingState>([]);
  const [filterAreas, setFilterAreas] = useState<string[]>([]);
  const [filterVinculos, setFilterVinculos] = useState<string[]>([]);
  const [filterSoloCuadros, setFilterSoloCuadros] = useState(false);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [modalOpen, setModalOpen] = useState(false);
  const [editingWorker, setEditingWorker] = useState<WorkerRecord | null>(null);
  const [deleteTargetIds, setDeleteTargetIds] = useState<string[] | null>(null);
  const [deleteTargetSummary, setDeleteTargetSummary] = useState<string>('');

  const effectiveGroupBy =
    prefs.groupBy === 'estamento' && prefs.groupCuadrosAsArea
      ? 'estamento_con_cuadros'
      : prefs.groupBy;

  const queryParams = useMemo<WorkerQuery>(() => {
    const vinculos = [...filterVinculos];
    if (plantillaQuickFilter?.key === 'vinculo' && !vinculos.includes(plantillaQuickFilter.value)) {
      vinculos.push(plantillaQuickFilter.value);
    }
    const primarySort = sorting[0];
    return {
      monthId: currentMonthId,
      search: searchText.trim() || undefined,
      estamentos: filterAreas.length > 0 ? filterAreas : undefined,
      vinculos: vinculos.length > 0 ? vinculos : undefined,
      plazaOcupada: plantillaQuickFilter?.key === 'plazaOcupada' ? false : undefined,
      includeVacantes: prefs.showVacantes,
      soloCuadros: filterSoloCuadros || undefined,
      groupBy: effectiveGroupBy,
      sortBy: primarySort?.id || undefined,
      sortDir: primarySort ? (primarySort.desc ? 'desc' : 'asc') : undefined,
      page,
      pageSize: PAGE_SIZE,
    };
  }, [
    currentMonthId,
    searchText,
    filterAreas,
    filterVinculos,
    filterSoloCuadros,
    plantillaQuickFilter,
    prefs.showVacantes,
    effectiveGroupBy,
    sorting,
    page,
  ]);

  const { data: pageResult, error: workersError } = useWorkersPageQuery(queryParams);
  const workers = pageResult?.items ?? [];
  const filteredIds = useMemo(
    () => (pageResult?.filteredIds && pageResult.filteredIds.length > 0 ? pageResult.filteredIds : workers.map((w) => w.id)),
    [pageResult?.filteredIds, workers]
  );
  const totalCount = pageResult?.totalCount ?? 0;
  const filteredCount = pageResult?.filteredCount ?? 0;
  const grandTotalCents = pageResult?.grandTotalCents ?? 0;
  const groupSummaryMap = useMemo(() => {
    const map = new Map<string, NonNullable<typeof pageResult>['groupSummaries'][number]>();
    for (const s of pageResult?.groupSummaries ?? []) {
      map.set(s.groupKey, s);
    }
    return map;
  }, [pageResult?.groupSummaries]);
  const totalPages = Math.max(1, Math.ceil(filteredCount / PAGE_SIZE));

  const { data: schema = [] } = useSchemaQuery();
  const { data: catalogs = [] } = useCatalogsQuery();
  const { data: scales = [] } = useSalaryScalesQuery();
  const { data: auditItems = [] } = useAuditQuery(currentMonthId || undefined);

  const openAuditWorkerIds = useMemo(() => {
    const set = new Set<string>();
    for (const a of auditItems) {
      if (a.status === 'open' && a.workerId) set.add(a.workerId);
    }
    return set;
  }, [auditItems]);

  const saveWorker = useSaveWorkerMutation(currentMonthId);
  const deleteWorkers = useDeleteWorkersMutation(currentMonthId);
  const saveCatalog = useSaveCatalogMutation();

  const areaCatalogOpts = useMemo(
    () =>
      catalogs
        .filter((c) => c.catalogKey === 'estamentos' && c.active && c.label.toLowerCase() !== 'cuadros')
        .map((c) => c.label),
    [catalogs]
  );

  const columns = useMemo<DataColumnDef<WorkerRecord>[]>(() => {
    const baseCols: DataColumnDef<WorkerRecord>[] = [];
    const sortedSchema = [...schema].sort((a, b) => a.sortOrder - b.sortOrder);

    for (const col of sortedSchema) {
      if (INDICATOR_GOVERNED_SCHEMA_KEYS.has(col.key)) continue;

      if (col.key === 'id_tarjeta') {
        baseCols.push({
          id: 'id_tarjeta',
          accessorFn: (w) => w.idTarjeta ?? 999999999,
          header: col.label || 'ID',
          meta: { label: col.label || 'ID', defaultWidth: col.width || 72, align: 'center' } satisfies DataTableColumnMeta,
          cell: ({ row }) => (
            <span className="mono-num">
              {row.original.idTarjeta != null ? row.original.idTarjeta : '—'}
            </span>
          ),
        });
      } else if (col.key === 'nombre') {
        baseCols.push({
          id: 'nombre',
          accessorKey: 'nombre',
          header: col.label,
          meta: { label: col.label, defaultWidth: col.width, isName: true } satisfies DataTableColumnMeta,
          cell: ({ row }) => {
            const w = row.original;
            const activeTags = INDICATOR_META.filter(
              (m) =>
                prefs.indicatorDisplay[m.key] === 'tag' &&
                isIndicatorActive(m.key, w, openAuditWorkerIds)
            );
            return (
              <div style={{ display: 'flex', flexDirection: 'column', overflow: 'hidden', lineHeight: 1.2, width: '100%' }}>
                <span style={{ display: 'flex', alignItems: 'center', gap: '5px', overflow: 'hidden' }}>
                  <span
                    style={{
                      fontWeight: w.plazaOcupada ? 500 : 400,
                      fontStyle: w.plazaOcupada ? 'normal' : 'italic',
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                      whiteSpace: 'nowrap',
                    }}
                  >
                    {w.plazaOcupada ? w.nombre : 'Vacante'}
                  </span>
                  {activeTags.map((tag) => (
                    <Badge
                      key={tag.key}
                      size="small"
                      appearance="tint"
                      color={INDICATOR_COLOR[tag.key]}
                      style={{ flexShrink: 0 }}
                    >
                      {tag.shortLabel}
                    </Badge>
                  ))}
                </span>
                {prefs.cargoMode === 'under-name' && (
                  <span
                    style={{
                      fontSize: '11px',
                      color: tokens.colorNeutralForeground3,
                      overflow: 'hidden',
                      textOverflow: 'ellipsis',
                    }}
                  >
                    {w.cargo}
                  </span>
                )}
              </div>
            );
          },
        });
      } else if (col.key === 'cargo') {
        baseCols.push({
          id: 'cargo',
          accessorKey: 'cargo',
          header: col.label,
          meta: { label: col.label, defaultWidth: col.width, isCargo: true } satisfies DataTableColumnMeta,
        });
      } else if (col.key === 'ci') {
        baseCols.push({
          id: 'ci',
          accessorKey: 'ci',
          header: col.label,
          meta: { label: col.label, defaultWidth: col.width, align: 'center' } satisfies DataTableColumnMeta,
          cell: ({ row }) => {
            const w = row.original;
            if (!w.plazaOcupada) {
              return <span style={{ color: tokens.colorNeutralForeground4 }}>—</span>;
            }
            if (!w.ci.trim()) {
              return (
                <Badge size="small" appearance="tint" color="danger">
                  Sin CI
                </Badge>
              );
            }
            return <span className="mono-num">{w.ci}</span>;
          },
        });
      } else if (
        col.key === 'plaza' ||
        col.key === 'categoria' ||
        col.key === 'grupo' ||
        col.key === 'estamento' ||
        col.key === 'vinculo'
      ) {
        const displayLabel = col.key === 'estamento' ? 'Área' : col.label;
        baseCols.push({
          id: col.key,
          accessorKey: col.key,
          header: displayLabel,
          meta: {
            label: displayLabel,
            defaultWidth: col.width,
            align: col.key === 'categoria' || col.key === 'grupo' ? 'center' : 'left',
          } satisfies DataTableColumnMeta,
        });
      } else if (col.key === 'total_calculado') {
        baseCols.push({
          id: 'total_calculado',
          accessorKey: 'calculatedTotalCents',
          header: col.label,
          meta: { label: col.label, defaultWidth: col.width, align: 'right' } satisfies DataTableColumnMeta,
          cell: ({ row }) => (
            <strong className="mono-num">{formatCubanCents(row.original.calculatedTotalCents)}</strong>
          ),
        });
      } else if (col.fieldType === 'money') {
        baseCols.push({
          id: col.key,
          accessorFn: (w) => (typeof w.fields[col.key] === 'number' ? (w.fields[col.key] as number) : 0),
          header: col.label,
          meta: { label: col.label, defaultWidth: col.width, align: 'right' } satisfies DataTableColumnMeta,
          cell: ({ getValue }) => {
            const cents = Number(getValue() ?? 0);
            return (
              <span
                className="mono-num"
                style={{ color: cents === 0 ? tokens.colorNeutralForeground4 : undefined }}
              >
                {cents === 0 ? '—' : formatCubanCents(cents)}
              </span>
            );
          },
        });
      } else {
        baseCols.push({
          id: col.key,
          accessorFn: (w) => w.fields[col.key] ?? '',
          header: col.label,
          meta: { label: col.label, defaultWidth: col.width, align: 'center' } satisfies DataTableColumnMeta,
        });
      }
    }

    // Columnas dinámicas para indicadores configurados como 'column'
    for (const ind of INDICATOR_META) {
      if (prefs.indicatorDisplay[ind.key] !== 'column') continue;
      baseCols.push({
        id: `ind_${ind.key}`,
        accessorFn: (w) => (isIndicatorActive(ind.key, w, openAuditWorkerIds) ? 1 : 0),
        header: ind.shortLabel,
        meta: {
          label: `Indicador: ${ind.label}`,
          defaultWidth: 105,
          align: 'center',
        } satisfies DataTableColumnMeta,
        cell: ({ row }) => {
          const active = isIndicatorActive(ind.key, row.original, openAuditWorkerIds);
          return active ? (
            <Badge size="small" appearance="tint" color={INDICATOR_COLOR[ind.key]}>
              Sí
            </Badge>
          ) : (
            <span style={{ color: tokens.colorNeutralForeground4 }}>—</span>
          );
        },
      });
    }

    return baseCols;
  }, [schema, prefs.cargoMode, prefs.indicatorDisplay, openAuditWorkerIds]);

  const effectiveHiddenColumns = useMemo(() => {
    const schemaDefaultHidden = schema
      .filter((c) => !c.visible && !INDICATOR_GOVERNED_SCHEMA_KEYS.has(c.key))
      .map((c) => c.key);
    if (prefs.hiddenColumns === null || prefs.hiddenColumns === undefined) {
      return schemaDefaultHidden;
    }
    return prefs.hiddenColumns;
  }, [schema, prefs.hiddenColumns]);

  const toggleColumn = (colId: string) => {
    const current = new Set(effectiveHiddenColumns);
    if (current.has(colId)) current.delete(colId);
    else current.add(colId);
    updateTablePrefs('plantilla', { hiddenColumns: Array.from(current) });
  };

  const setIndicatorMode = (key: IndicatorKey, mode: IndicatorDisplayMode) => {
    updateTablePrefs('plantilla', {
      indicatorDisplay: {
        ...prefs.indicatorDisplay,
        [key]: mode,
      },
    });
  };

  const handleExport = async () => {
    if (!canExport || !currentMonthId) return;
    try {
      const res = await dataAdapter.exportWorkbook(
        { kind: 'single_month', monthId: currentMonthId },
        `RH_Salud_${activeMonth?.period ?? 'mes'}.xlsx`
      );
      if (res.cancelled) return;
      pushBanner({
        intent: 'success',
        title: 'Exportación Excel (.xlsx) completada',
        body: `Libro guardado con ${res.exportedCount} registros y encabezados por Área.`,
      });
    } catch (err) {
      pushBanner({
        intent: 'error',
        title: 'Error al exportar Excel',
        body: err instanceof Error ? err.message : 'No se pudo generar el libro .xlsx.',
      });
    }
  };

  const handleCreateCatalogOption = async (catalogKey: CatalogItem['catalogKey'], label: string) => {
    try {
      await saveCatalog.mutateAsync({
        id: '',
        catalogKey,
        code: label.slice(0, 4).toUpperCase(),
        label,
        sortOrder: catalogs.length * 10 + 10,
        active: true,
      });
    } catch (err) {
      pushBanner({
        intent: 'error',
        title: 'No se pudo guardar en catálogo',
        body: err instanceof Error ? err.message : 'Error guardando opción.',
      });
    }
  };

  const canMutate = isAdmin && Boolean(activeMonth) && !activeMonth?.closed;
  const activeFilterCount =
    filterAreas.length +
    filterVinculos.length +
    (filterSoloCuadros ? 1 : 0) +
    (plantillaQuickFilter ? 1 : 0);

  return (
    <div className={styles.page}>
      <div className={styles.header}>
        <div>
          <Text size={600} weight="semibold" style={{ display: 'block' }}>
            Plantilla y Nómina
          </Text>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
            {activeMonth?.label ?? 'Sin meses'} ·{' '}
            {activeMonth ? (activeMonth.closed ? 'Mes cerrado (solo lectura)' : 'Mes abierto') : 'Sin periodo activo'} ·
            Dinero exacto en centavos CUP
          </Text>
        </div>

        <Dropdown
          size="small"
          aria-label="Mes activo"
          value={activeMonth?.label ?? 'Sin mes disponible'}
          selectedOptions={currentMonthId ? [currentMonthId] : []}
          onOptionSelect={(_, d) => {
            if (d.optionValue) {
              setActiveMonthId(d.optionValue);
              setPage(1);
              setSelectedIds([]);
            }
          }}
          style={{ minWidth: '175px' }}
        >
          {months.map((m) => (
            <Option key={m.monthId} value={m.monthId} text={m.label}>
              {m.label} ({m.period}){m.closed ? ' · Cerrado' : ''}
            </Option>
          ))}
        </Dropdown>
      </div>

      {workersError && (
        <MessageBar intent="error">
          <MessageBarBody>
            {workersError instanceof Error ? workersError.message : 'No se pudieron cargar los trabajadores.'}
          </MessageBarBody>
        </MessageBar>
      )}

      <DataTable
        tableId="plantilla"
        rows={workers}
        columns={columns}
        rowHeight={prefs.cargoMode === 'under-name' ? 44 : 35}
        isRowMuted={(w) => !w.plazaOcupada}
        zebraRows={zebraRows}
        searchPlaceholder="Buscar por ID tarjeta, nombre, CI, cargo, plaza o campo…"
        searchValue={searchText}
        onSearchChange={(val) => {
          setSearchText(val);
          setPage(1);
        }}
        getSearchText={(w) => `${w.idTarjeta ?? ''} ${w.nombre} ${w.ci} ${w.cargo} ${w.plaza}`}
        disableClientSearchFilter
        manualSorting
        sorting={sorting}
        onSortingChange={(next) => {
          setSorting(next);
          setPage(1);
        }}
        groupByOptions={GROUP_BY_OPTIONS}
        groupBy={prefs.groupBy}
        onGroupByChange={(g) => updateTablePrefs('plantilla', { groupBy: g })}
        getGroupValue={(w) => {
          if (effectiveGroupBy === 'estamento_con_cuadros') {
            return w.esCuadro ? 'Cuadros' : w.estamento;
          }
          if (prefs.groupBy === 'categoria') return w.categoria;
          if (prefs.groupBy === 'grupo') return w.grupo;
          if (prefs.groupBy === 'cargo') return w.cargo;
          if (prefs.groupBy === 'plaza') return w.plaza;
          if (prefs.groupBy === 'vinculo') return w.vinculo;
          return w.estamento;
        }}
        summarizeGroup={(groupKey, items) => {
          const serverSum = groupSummaryMap.get(groupKey);
          if (serverSum) {
            const pageNote = serverSum.count > items.length ? ` (mostrando ${items.length})` : '';
            const cuadrosNote = serverSum.cuadroCount ? ` · ${serverSum.cuadroCount} cuadros` : '';
            return {
              groupKey,
              label: groupKey,
              count: serverSum.count,
              detailText: `${serverSum.count} plazas${pageNote} · ${serverSum.occupiedCount} cubiertas · ${serverSum.vacantCount} vacantes${cuadrosNote}`,
              totalText: formatCubanCents(serverSum.totalCents, true),
            };
          }
          const cubiertas = items.filter((i) => i.plazaOcupada).length;
          const vacantes = items.length - cubiertas;
          const cuadros = items.filter((i) => i.esCuadro).length;
          const sum = items.reduce((a, i) => a + i.calculatedTotalCents, 0);
          return {
            groupKey,
            label: groupKey,
            count: items.length,
            detailText: `${items.length} plazas · ${cubiertas} cubiertas · ${vacantes} vacantes${cuadros ? ` · ${cuadros} cuadros` : ''}`,
            totalText: formatCubanCents(sum, true),
          };
        }}
        hiddenColumns={effectiveHiddenColumns}
        onToggleColumn={toggleColumn}
        columnAligns={prefs.columnAligns}
        onChangeColumnAlign={(colId, align) =>
          updateTablePrefs('plantilla', { columnAligns: { ...prefs.columnAligns, [colId]: align } })
        }
        columnWidths={prefs.columnWidths}
        onResizeColumn={(colId, width) =>
          updateTablePrefs('plantilla', { columnWidths: { ...prefs.columnWidths, [colId]: width } })
        }
        cargoMode={prefs.cargoMode}
        onCargoModeChange={(mode) => updateTablePrefs('plantilla', { cargoMode: mode })}
        settingsPopoverExtra={
          <>
            <Text weight="semibold" size={300}>
              Opciones de Plantilla
            </Text>
            <Switch
              checked={prefs.showVacantes}
              label="Mostrar plazas vacantes (gris)"
              onChange={(_, d) => {
                setPage(1);
                updateTablePrefs('plantilla', { showVacantes: d.checked });
              }}
            />
            <Switch
              checked={prefs.groupCuadrosAsArea}
              label="Agrupar Cuadros como Área"
              onChange={(_, d) => {
                setPage(1);
                updateTablePrefs('plantilla', { groupCuadrosAsArea: d.checked });
              }}
            />
            <Switch
              checked={zebraRows}
              label="Filas alternadas (cebra)"
              onChange={(_, d) => setZebraRows(d.checked)}
            />
            <Divider />
            <Text weight="semibold" size={200} style={{ color: tokens.colorNeutralForeground3 }}>
              Indicadores (Etiqueta · Columna · Oculto)
            </Text>
            {INDICATOR_META.map((ind) => {
              const mode = prefs.indicatorDisplay[ind.key];
              return (
                <div key={ind.key} className={styles.indicatorRow}>
                  <Text size={200} style={{ overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>
                    {ind.shortLabel}
                  </Text>
                  <div className={styles.indicatorModeBtns}>
                    <Button
                      size="small"
                      appearance={mode === 'tag' ? 'primary' : 'subtle'}
                      onClick={() => setIndicatorMode(ind.key, 'tag')}
                    >
                      Tag
                    </Button>
                    <Button
                      size="small"
                      appearance={mode === 'column' ? 'primary' : 'subtle'}
                      onClick={() => setIndicatorMode(ind.key, 'column')}
                    >
                      Col
                    </Button>
                    <Button
                      size="small"
                      appearance={mode === 'hidden' ? 'primary' : 'subtle'}
                      onClick={() => setIndicatorMode(ind.key, 'hidden')}
                    >
                      Oculto
                    </Button>
                  </div>
                </div>
              );
            })}
            <Divider />
          </>
        }
        enableSelection={canMutate}
        selectedIds={selectedIds}
        onSelectionChange={setSelectedIds}
        canEdit={canMutate}
        onEditRow={(w) => {
          setEditingWorker(w);
          setModalOpen(true);
        }}
        onCopyRow={(w) => {
          setEditingWorker({
            ...w,
            id: '',
            idTarjeta: null,
            ci: '',
            plaza: 'Plantilla',
            nombre: `${w.nombre} (Copia)`,
          });
          setModalOpen(true);
        }}
        onDeleteRow={(w) => {
          setDeleteTargetIds([w.id]);
          setDeleteTargetSummary(
            `¿Eliminar a "${w.nombre}" (${w.ci || 'Sin CI'} · ${w.plaza}) del mes ${activeMonth?.label ?? ''}?`
          );
        }}
        activeFilterCount={activeFilterCount}
        filterPopoverContent={
          <div style={{ display: 'flex', flexDirection: 'column', gap: '8px' }}>
            <Checkbox
              checked={filterSoloCuadros}
              label="Solo Cuadros (Dirigentes)"
              onChange={(_, d) => {
                setPage(1);
                setFilterSoloCuadros(Boolean(d.checked));
              }}
            />
            <Text weight="semibold" size={200}>
              Áreas
            </Text>
            {areaCatalogOpts.map((est) => (
              <Checkbox
                key={est}
                checked={filterAreas.includes(est)}
                label={est}
                onChange={() => {
                  setPage(1);
                  setFilterAreas((prev) =>
                    prev.includes(est) ? prev.filter((x) => x !== est) : [...prev, est]
                  );
                }}
              />
            ))}
            <Text weight="semibold" size={200} style={{ marginTop: '6px' }}>
              Vínculo laboral
            </Text>
            {['Plantilla', 'Pluriempleo', 'Contrato Determinado', 'Misión'].map((vin) => (
              <Checkbox
                key={vin}
                checked={filterVinculos.includes(vin)}
                label={vin}
                onChange={() => {
                  setPage(1);
                  setFilterVinculos((prev) =>
                    prev.includes(vin) ? prev.filter((x) => x !== vin) : [...prev, vin]
                  );
                }}
              />
            ))}
            <Button
              size="small"
              appearance="subtle"
              onClick={() => {
                setPage(1);
                setFilterAreas([]);
                setFilterVinculos([]);
                setFilterSoloCuadros(false);
                setPlantillaQuickFilter(null);
              }}
            >
              Limpiar filtros
            </Button>
          </div>
        }
        quickFilterTags={
          searchText.trim() || plantillaQuickFilter || activeFilterCount > 0 ? (
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: '4px', flexWrap: 'wrap' }}>
              {plantillaQuickFilter && (
                <Button
                  size="small"
                  appearance="subtle"
                  icon={<DismissRegular />}
                  iconPosition="after"
                  onClick={() => {
                    setPage(1);
                    setPlantillaQuickFilter(null);
                  }}
                >
                  Filtro: {plantillaQuickFilter.label}
                </Button>
              )}
              {filterSoloCuadros && (
                <Button
                  size="small"
                  appearance="subtle"
                  icon={<DismissRegular />}
                  iconPosition="after"
                  onClick={() => {
                    setPage(1);
                    setFilterSoloCuadros(false);
                  }}
                >
                  Solo Cuadros
                </Button>
              )}
              {searchText.trim() && (
                <Button
                  size="small"
                  appearance="subtle"
                  icon={<DismissRegular />}
                  iconPosition="after"
                  onClick={() => {
                    setSearchText('');
                    setPage(1);
                  }}
                >
                  Búsqueda: "{searchText.trim()}"
                </Button>
              )}
              {(activeFilterCount > 0 || searchText.trim()) && (
                <Button
                  size="small"
                  appearance="subtle"
                  onClick={() => {
                    setSearchText('');
                    setFilterAreas([]);
                    setFilterVinculos([]);
                    setFilterSoloCuadros(false);
                    setPlantillaQuickFilter(null);
                    setPage(1);
                  }}
                >
                  Limpiar todo
                </Button>
              )}
            </span>
          ) : null
        }
        topActions={
          <>
            {canMutate && filteredCount > workers.length && (
              <Button
                size="small"
                appearance="subtle"
                onClick={() => {
                  const allFilteredSelected =
                    filteredIds.length > 0 && filteredIds.every((id) => selectedIds.includes(id));
                  setSelectedIds(allFilteredSelected ? [] : filteredIds);
                }}
              >
                {filteredIds.length > 0 && filteredIds.every((id) => selectedIds.includes(id))
                  ? 'Deseleccionar filtrados'
                  : `Seleccionar ${formatIntegerLocale(filteredCount)} filtrados`}
              </Button>
            )}
            {selectedIds.length > 0 && canMutate && (
              <Button
                size="small"
                appearance="outline"
                icon={<DeleteRegular />}
                onClick={() => {
                  if (selectedIds.length === 1) {
                    const one = workers.find((w) => w.id === selectedIds[0]);
                    setDeleteTargetSummary(
                      one
                        ? `¿Eliminar a "${one.nombre}" (${one.ci || 'Sin CI'} · ${one.plaza}) del mes ${activeMonth?.label ?? ''}?`
                        : `¿Eliminar el registro seleccionado del mes ${activeMonth?.label ?? ''}?`
                    );
                  } else {
                    setDeleteTargetSummary(
                      `¿Eliminar los ${selectedIds.length} registros seleccionados del mes ${activeMonth?.label ?? ''}?`
                    );
                  }
                  setDeleteTargetIds([...selectedIds]);
                }}
              >
                Eliminar ({selectedIds.length})
              </Button>
            )}
            {canExport && (
              <Button
                size="small"
                appearance="outline"
                icon={<ArrowDownloadRegular />}
                disabled={!currentMonthId}
                onClick={handleExport}
              >
                Exportar Excel
              </Button>
            )}
            {canMutate && (
              <Button
                size="small"
                appearance="primary"
                icon={<AddRegular />}
                onClick={() => {
                  setEditingWorker(null);
                  setModalOpen(true);
                }}
              >
                Nuevo trabajador
              </Button>
            )}
          </>
        }
        footerLeftExtra={
          filteredCount > PAGE_SIZE || page > 1 ? (
            <span style={{ display: 'inline-flex', alignItems: 'center', gap: '4px' }}>
              <span>· Total mes SQLite: {formatIntegerLocale(totalCount)}</span>
              <Button
                size="small"
                appearance="subtle"
                icon={<ChevronLeftRegular />}
                disabled={page <= 1}
                onClick={() => setPage((p) => Math.max(1, p - 1))}
                aria-label="Página anterior"
              />
              <span className="tabular-nums">
                Pág. {page}/{totalPages}
              </span>
              <Button
                size="small"
                appearance="subtle"
                icon={<ChevronRightRegular />}
                disabled={page >= totalPages}
                onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
                aria-label="Página siguiente"
              />
            </span>
          ) : totalCount !== workers.length ? (
            <span>· Total mes SQLite: {formatIntegerLocale(totalCount)}</span>
          ) : null
        }
        footerTotalLabel="Nómina filtrada (SQLite)"
        footerTotalValue={formatCubanCents(grandTotalCents, true)}
        emptyTitle={
          months.length === 0
            ? 'No hay meses creados en SQLite'
            : searchText.trim() || activeFilterCount > 0
              ? 'Sin resultados para la búsqueda o filtros activos'
              : 'Sin trabajadores registrados en este mes'
        }
        emptyDescription={
          months.length === 0
            ? 'Cree un mes desde la pestaña Meses o importe un Excel desde Administración.'
            : searchText.trim() || activeFilterCount > 0
              ? 'Ningún registro coincide con el criterio actual. Pulse "Limpiar todo" para ver la nómina completa del mes.'
              : canMutate
                ? 'Agregue un trabajador manualmente o importe una hoja Excel desde Administración.'
                : 'Seleccione otro mes o ajuste los filtros.'
        }
      />

      <WorkerModal
        open={modalOpen}
        monthId={currentMonthId}
        initialWorker={editingWorker}
        existingWorkers={workers}
        schema={schema}
        catalogs={catalogs}
        scales={scales}
        isAdmin={isAdmin}
        onCreateCatalogOption={handleCreateCatalogOption}
        onClose={() => setModalOpen(false)}
        onSave={async (w) => {
          const saved = await saveWorker.mutateAsync(w);
          pushBanner({
            intent: 'success',
            title: editingWorker?.id ? 'Registro actualizado' : 'Registro guardado',
            body: `${saved.plazaOcupada ? saved.nombre : 'Vacante'} · Tarjeta ${
              saved.idTarjeta != null ? `#${saved.idTarjeta}` : '—'
            } · Total: ${formatCubanCents(saved.calculatedTotalCents, true)}.`,
          });
        }}
      />

      <Dialog open={Boolean(deleteTargetIds)} onOpenChange={(_, d) => !d.open && setDeleteTargetIds(null)}>
        <DialogSurface style={{ maxWidth: '420px' }}>
          <DialogBody>
            <DialogTitle>Confirmar eliminación</DialogTitle>
            <DialogContent>{deleteTargetSummary}</DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => setDeleteTargetIds(null)}>
                Cancelar
              </Button>
              <Button
                appearance="primary"
                style={{ backgroundColor: tokens.colorPaletteRedBackground3 }}
                onClick={async () => {
                  if (!deleteTargetIds || deleteTargetIds.length === 0) return;
                  try {
                    await deleteWorkers.mutateAsync(deleteTargetIds);
                    setSelectedIds([]);
                    setDeleteTargetIds(null);
                  } catch (err) {
                    pushBanner({
                      intent: 'error',
                      title: 'No se pudo eliminar',
                      body: err instanceof Error ? err.message : 'Error eliminando registros.',
                    });
                  }
                }}
              >
                Eliminar definitivamente
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </div>
  );
}
