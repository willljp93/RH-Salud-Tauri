import { useMemo, useState } from 'react';
import {
  Button,
  Checkbox,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Dropdown,
  makeStyles,
  MessageBar,
  MessageBarBody,
  Option,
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
  useCatalogsQuery,
  useDeleteWorkersMutation,
  useMonthsQuery,
  useSalaryScalesQuery,
  useSaveCatalogMutation,
  useSaveWorkerMutation,
  useSchemaQuery,
  useWorkersPageQuery,
} from '../api/hooks';
import type { CatalogItem, WorkerQuery, WorkerRecord } from '../api/types';
import { useAppStore } from '../store/useAppStore';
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
});

const GROUP_BY_OPTIONS = [
  { value: 'estamento', label: 'Agrupar: Estamento' },
  { value: 'categoria', label: 'Agrupar: Categoría' },
  { value: 'grupo', label: 'Agrupar: Grupo' },
  { value: 'cargo', label: 'Agrupar: Cargo' },
  { value: 'plaza', label: 'Agrupar: Plaza' },
  { value: 'vinculo', label: 'Agrupar: Vínculo' },
  { value: 'none', label: 'Sin agrupar' },
];

const PAGE_SIZE = 200;

export function PlantillaPage() {
  const styles = useStyles();
  const {
    sessionUser,
    activeMonthId,
    setActiveMonthId,
    tablePrefs,
    updateTablePrefs,
    plantillaQuickFilter,
    setPlantillaQuickFilter,
    pushBanner,
  } = useAppStore();

  const isAdmin = sessionUser?.role === 'admin';
  const canExport = isAdmin || Boolean(sessionUser?.canExport);
  const prefs = tablePrefs.plantilla ?? {
    hiddenColumns: [],
    columnWidths: {},
    columnAligns: {},
    groupBy: 'estamento',
    cargoMode: 'column' as const,
  };

  const { data: months = [] } = useMonthsQuery();
  const currentMonthId = months.some((m) => m.monthId === activeMonthId)
    ? activeMonthId
    : months[0]?.monthId ?? '';
  const activeMonth = months.find((m) => m.monthId === currentMonthId);

  const [searchText, setSearchText] = useState('');
  const [page, setPage] = useState(1);
  const [filterEstamentos, setFilterEstamentos] = useState<string[]>([]);
  const [filterVinculos, setFilterVinculos] = useState<string[]>([]);
  const [selectedIds, setSelectedIds] = useState<string[]>([]);
  const [modalOpen, setModalOpen] = useState(false);
  const [editingWorker, setEditingWorker] = useState<WorkerRecord | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<WorkerRecord[] | null>(null);

  const queryParams = useMemo<WorkerQuery>(() => {
    const vinculos = [...filterVinculos];
    if (plantillaQuickFilter?.key === 'vinculo' && !vinculos.includes(plantillaQuickFilter.value)) {
      vinculos.push(plantillaQuickFilter.value);
    }
    return {
      monthId: currentMonthId,
      search: searchText.trim() || undefined,
      estamentos: filterEstamentos.length > 0 ? filterEstamentos : undefined,
      vinculos: vinculos.length > 0 ? vinculos : undefined,
      plazaOcupada: plantillaQuickFilter?.key === 'plazaOcupada' ? false : undefined,
      groupBy: prefs.groupBy,
      page,
      pageSize: PAGE_SIZE,
    };
  }, [currentMonthId, searchText, filterEstamentos, filterVinculos, plantillaQuickFilter, prefs.groupBy, page]);

  const { data: pageResult, error: workersError } = useWorkersPageQuery(queryParams);
  const workers = pageResult?.items ?? [];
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

  const saveWorker = useSaveWorkerMutation(currentMonthId);
  const deleteWorkers = useDeleteWorkersMutation(currentMonthId);
  const saveCatalog = useSaveCatalogMutation();

  const estamentoCatalogOpts = useMemo(
    () => catalogs.filter((c) => c.catalogKey === 'estamentos' && c.active).map((c) => c.label),
    [catalogs]
  );

  const columns = useMemo<DataColumnDef<WorkerRecord>[]>(() => {
    const baseCols: DataColumnDef<WorkerRecord>[] = [];
    const sortedSchema = [...schema].sort((a, b) => a.sortOrder - b.sortOrder);

    for (const col of sortedSchema) {
      if (col.key === 'nombre') {
        baseCols.push({
          id: 'nombre',
          accessorKey: 'nombre',
          header: col.label,
          meta: { label: col.label, defaultWidth: col.width, isName: true } satisfies DataTableColumnMeta,
          cell: ({ row }) => {
            const w = row.original;
            return (
              <div style={{ display: 'flex', flexDirection: 'column', overflow: 'hidden', lineHeight: 1.2 }}>
                <span style={{ fontWeight: 500, overflow: 'hidden', textOverflow: 'ellipsis' }}>
                  {w.nombre}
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
          cell: ({ getValue }) => <span className="mono-num">{String(getValue())}</span>,
        });
      } else if (
        col.key === 'plaza' ||
        col.key === 'categoria' ||
        col.key === 'grupo' ||
        col.key === 'estamento' ||
        col.key === 'vinculo'
      ) {
        baseCols.push({
          id: col.key,
          accessorKey: col.key,
          header: col.label,
          meta: {
            label: col.label,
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
    return baseCols;
  }, [schema, prefs.cargoMode]);

  const effectiveHiddenColumns = useMemo(() => {
    const schemaDefaultHidden = schema.filter((c) => !c.visible).map((c) => c.key);
    if (prefs.hiddenColumns.length === 0) return schemaDefaultHidden;
    return prefs.hiddenColumns;
  }, [schema, prefs.hiddenColumns]);

  const toggleColumn = (colId: string) => {
    const current = new Set(effectiveHiddenColumns);
    if (current.has(colId)) current.delete(colId);
    else current.add(colId);
    updateTablePrefs('plantilla', { hiddenColumns: Array.from(current) });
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
        body: `Libro guardado con ${res.exportedCount} registros y encabezados de estamento.`,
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
    filterEstamentos.length + filterVinculos.length + (plantillaQuickFilter ? 1 : 0);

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
        searchPlaceholder="Buscar por nombre, CI, cargo, plaza o campo visible…"
        searchValue={searchText}
        onSearchChange={(val) => {
          setSearchText(val);
          setPage(1);
        }}
        getSearchText={(w) => `${w.nombre} ${w.ci} ${w.cargo} ${w.plaza}`}
        disableClientSearchFilter
        groupByOptions={GROUP_BY_OPTIONS}
        groupBy={prefs.groupBy}
        onGroupByChange={(g) => updateTablePrefs('plantilla', { groupBy: g })}
        getGroupValue={(w) => {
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
            return {
              groupKey,
              label: groupKey,
              count: serverSum.count,
              detailText: `${serverSum.count} plazas${pageNote} · ${serverSum.occupiedCount} cubiertas · ${serverSum.vacantCount} vacantes · ${serverSum.misionCount} misión · ${serverSum.pluriempleoCount} pluriempleo`,
              totalText: formatCubanCents(serverSum.totalCents, true),
            };
          }
          const cubiertas = items.filter((i) => i.plazaOcupada).length;
          const vacantes = items.length - cubiertas;
          const mision = items.filter((i) => i.enMision || i.vinculo === 'Misión').length;
          const pluri = items.filter((i) => i.vinculo === 'Pluriempleo').length;
          const sum = items.reduce((a, i) => a + i.calculatedTotalCents, 0);
          return {
            groupKey,
            label: groupKey,
            count: items.length,
            detailText: `${items.length} plazas · ${cubiertas} cubiertas · ${vacantes} vacantes · ${mision} misión · ${pluri} pluriempleo`,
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
        enableSelection={canMutate}
        selectedIds={selectedIds}
        onSelectionChange={setSelectedIds}
        canEdit={canMutate}
        onEditRow={(w) => {
          setEditingWorker(w);
          setModalOpen(true);
        }}
        onCopyRow={(w) => {
          setEditingWorker({ ...w, id: '', ci: '', plaza: 'Plantilla', nombre: `${w.nombre} (Copia)` });
          setModalOpen(true);
        }}
        onDeleteRow={(w) => setDeleteTarget([w])}
        activeFilterCount={activeFilterCount}
        filterPopoverContent={
          <div style={{ display: 'flex', flexDirection: 'column', gap: '8px' }}>
            <Text weight="semibold" size={200}>
              Estamentos
            </Text>
            {estamentoCatalogOpts.map((est) => (
              <Checkbox
                key={est}
                checked={filterEstamentos.includes(est)}
                label={est}
                onChange={() => {
                  setPage(1);
                  setFilterEstamentos((prev) =>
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
                setFilterEstamentos([]);
                setFilterVinculos([]);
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
                    setFilterEstamentos([]);
                    setFilterVinculos([]);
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
            {selectedIds.length > 0 && canMutate && (
              <Button
                size="small"
                appearance="outline"
                icon={<DeleteRegular />}
                onClick={() => setDeleteTarget(workers.filter((w) => selectedIds.includes(w.id)))}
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
          await saveWorker.mutateAsync(w);
          pushBanner({
            intent: 'success',
            title: editingWorker?.id ? 'Trabajador actualizado' : 'Trabajador registrado',
            body: `${w.nombre} (${w.ci} · ${w.plaza}) · Total calculado: ${formatCubanCents(w.calculatedTotalCents, true)}.`,
          });
        }}
      />

      <Dialog open={Boolean(deleteTarget)} onOpenChange={(_, d) => !d.open && setDeleteTarget(null)}>
        <DialogSurface style={{ maxWidth: '420px' }}>
          <DialogBody>
            <DialogTitle>Confirmar eliminación</DialogTitle>
            <DialogContent>
              {deleteTarget?.length === 1
                ? `¿Eliminar a "${deleteTarget[0].nombre}" (${deleteTarget[0].ci} · ${deleteTarget[0].plaza}) del mes ${activeMonth?.label ?? ''}?`
                : `¿Eliminar los ${deleteTarget?.length ?? 0} registros seleccionados del mes ${activeMonth?.label ?? ''}?`}
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => setDeleteTarget(null)}>
                Cancelar
              </Button>
              <Button
                appearance="primary"
                style={{ backgroundColor: tokens.colorPaletteRedBackground3 }}
                onClick={async () => {
                  if (!deleteTarget) return;
                  try {
                    await deleteWorkers.mutateAsync(deleteTarget.map((w) => w.id));
                    setSelectedIds([]);
                    setDeleteTarget(null);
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
