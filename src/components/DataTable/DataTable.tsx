import { useMemo, useRef, useState } from 'react';
import {
  flexRender,
  type SortingState,
  type Updater,
} from '@tanstack/react-table';
import {
  getCoreRowModel,
  getSortedRowModel,
  useLegacyTable,
  type LegacyColumnDef,
} from '@tanstack/react-table/legacy';
import { useVirtualizer } from '@tanstack/react-virtual';
import {
  Button,
  Checkbox,
  Divider,
  Dropdown,
  Input,
  makeStyles,
  Option,
  Popover,
  PopoverSurface,
  PopoverTrigger,
  Radio,
  RadioGroup,
  Text,
  tokens,
  Tooltip,
} from '@fluentui/react-components';
import {
  ArrowSortDownLinesRegular,
  ArrowSortUpLinesRegular,
  ChevronDownRegular,
  ChevronRightRegular,
  CopyRegular,
  DeleteRegular,
  EditRegular,
  FilterRegular,
  SearchRegular,
  SettingsRegular,
  TextAlignCenterRegular,
  TextAlignLeftRegular,
  TextAlignRightRegular,
} from '@fluentui/react-icons';
import { useAppStore, type CargoDisplayMode, type ColumnAlign } from '../../store/useAppStore';

export type DataColumnDef<T extends { id: string }> = LegacyColumnDef<T, unknown>;

export interface DataTableGroupSummary {
  groupKey: string;
  label: string;
  count: number;
  detailText: string;
  totalText?: string;
}

export interface DataTableColumnMeta {
  label: string;
  align?: ColumnAlign;
  defaultWidth?: number;
  hideable?: boolean;
  isCargo?: boolean;
  isName?: boolean;
}

export interface DataTableProps<T extends { id: string }> {
  tableId: string;
  rows: T[];
  columns: DataColumnDef<T>[];
  searchPlaceholder?: string;
  getSearchText?: (row: T) => string;
  topActions?: React.ReactNode;
  filterPopoverContent?: React.ReactNode;
  activeFilterCount?: number;
  quickFilterTags?: React.ReactNode;
  groupByOptions?: Array<{ value: string; label: string }>;
  groupBy?: string;
  onGroupByChange?: (value: string) => void;
  getGroupValue?: (row: T) => string;
  summarizeGroup?: (groupKey: string, items: T[]) => DataTableGroupSummary;
  hiddenColumns?: string[];
  onToggleColumn?: (columnId: string) => void;
  columnAligns?: Record<string, ColumnAlign>;
  onChangeColumnAlign?: (columnId: string, align: ColumnAlign) => void;
  columnWidths?: Record<string, number>;
  onResizeColumn?: (columnId: string, width: number) => void;
  cargoMode?: CargoDisplayMode;
  onCargoModeChange?: (mode: CargoDisplayMode) => void;
  settingsPopoverExtra?: React.ReactNode;
  isRowMuted?: (row: T) => boolean;
  zebraRows?: boolean;
  enableSelection?: boolean;
  selectedIds?: string[];
  onSelectionChange?: (ids: string[]) => void;
  onEditRow?: (row: T) => void;
  onCopyRow?: (row: T) => void;
  onDeleteRow?: (row: T) => void;
  canEdit?: boolean;
  footerTotalLabel?: string;
  footerTotalValue?: string;
  emptyTitle?: string;
  emptyDescription?: string;
  maxHeight?: string;
  rowHeight?: number;
  searchValue?: string;
  onSearchChange?: (val: string) => void;
  disableClientSearchFilter?: boolean;
  sorting?: SortingState;
  onSortingChange?: (next: SortingState) => void;
  manualSorting?: boolean;
  footerLeftExtra?: React.ReactNode;
}

const useStyles = makeStyles({
  root: {
    display: 'flex',
    flexDirection: 'column',
    gap: '8px',
    minHeight: 0,
    flex: 1,
  },
  topBar: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '8px',
    flexWrap: 'wrap',
  },
  leftControls: {
    display: 'flex',
    alignItems: 'center',
    gap: '8px',
    flexWrap: 'wrap',
  },
  rightControls: {
    display: 'flex',
    alignItems: 'center',
    gap: '8px',
    flexWrap: 'wrap',
    marginLeft: 'auto',
  },
  searchBarRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '10px',
    flexWrap: 'wrap',
  },
  tableShell: {
    display: 'flex',
    flexDirection: 'column',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    borderRadius: '8px',
    backgroundColor: tokens.colorNeutralBackground1,
    overflow: 'hidden',
    flex: 1,
    minHeight: '260px',
  },
  scrollArea: {
    overflow: 'auto',
    flex: 1,
    position: 'relative',
  },
  headerRow: {
    display: 'flex',
    position: 'sticky',
    top: 0,
    zIndex: 5,
    backgroundColor: tokens.colorNeutralBackground3,
    borderBottomWidth: '1px',
    borderBottomStyle: 'solid',
    borderBottomColor: tokens.colorNeutralStroke2,
    minWidth: '100%',
  },
  headerCell: {
    position: 'relative',
    display: 'flex',
    alignItems: 'center',
    padding: '0 8px',
    height: '34px',
    fontSize: '12px',
    fontWeight: 600,
    color: tokens.colorNeutralForeground2,
    userSelect: 'none',
    flexShrink: 0,
    borderRightWidth: '1px',
    borderRightStyle: 'solid',
    borderRightColor: tokens.colorNeutralStroke3,
    boxSizing: 'border-box',
  },
  headerBtn: {
    display: 'flex',
    alignItems: 'center',
    gap: '4px',
    backgroundColor: 'transparent',
    border: 'none',
    color: 'inherit',
    fontWeight: 'inherit',
    fontSize: 'inherit',
    cursor: 'pointer',
    padding: 0,
    width: '100%',
    overflow: 'hidden',
    whiteSpace: 'nowrap',
    textOverflow: 'ellipsis',
  },
  resizer: {
    position: 'absolute',
    right: '-3px',
    top: 0,
    width: '6px',
    height: '100%',
    cursor: 'col-resize',
    zIndex: 6,
  },
  groupRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '12px',
    padding: '0 12px',
    backgroundColor: tokens.colorSubtleBackgroundSelected,
    borderBottomWidth: '1px',
    borderBottomStyle: 'solid',
    borderBottomColor: tokens.colorNeutralStroke2,
    cursor: 'pointer',
    fontSize: '12px',
    fontWeight: 600,
    color: tokens.colorBrandForeground1,
    minWidth: '100%',
    boxSizing: 'border-box',
    ':hover': {
      backgroundColor: tokens.colorSubtleBackgroundHover,
    },
  },
  dataRow: {
    display: 'flex',
    alignItems: 'center',
    borderBottomWidth: '1px',
    borderBottomStyle: 'solid',
    borderBottomColor: tokens.colorNeutralStroke3,
    backgroundColor: tokens.colorNeutralBackground1,
    fontSize: '12.5px',
    minWidth: '100%',
    boxSizing: 'border-box',
    ':hover': {
      backgroundColor: tokens.colorNeutralBackground1Hover,
    },
  },
  zebraRow: {
    backgroundColor: tokens.colorNeutralBackground2,
  },
  mutedRow: {
    backgroundColor: tokens.colorNeutralBackground3,
    color: tokens.colorNeutralForeground3,
  },
  cell: {
    display: 'flex',
    alignItems: 'center',
    padding: '0 8px',
    height: '100%',
    overflow: 'hidden',
    whiteSpace: 'nowrap',
    textOverflow: 'ellipsis',
    flexShrink: 0,
    boxSizing: 'border-box',
    borderRightWidth: '1px',
    borderRightStyle: 'solid',
    borderRightColor: tokens.colorNeutralStroke3,
  },
  actionsSticky: {
    position: 'sticky',
    right: 0,
    marginLeft: 'auto',
    backgroundColor: tokens.colorNeutralBackground1,
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'flex-end',
    gap: '2px',
    padding: '0 6px',
    flexShrink: 0,
    borderLeftWidth: '1px',
    borderLeftStyle: 'solid',
    borderLeftColor: tokens.colorNeutralStroke2,
    height: '100%',
    zIndex: 2,
  },
  footer: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    padding: '7px 12px',
    borderTopWidth: '1px',
    borderTopStyle: 'solid',
    borderTopColor: tokens.colorNeutralStroke2,
    backgroundColor: tokens.colorNeutralBackground2,
    fontSize: '12.5px',
    gap: '12px',
    flexWrap: 'wrap',
  },
  emptyState: {
    padding: '38px 20px',
    textAlign: 'center',
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'center',
    gap: '6px',
    color: tokens.colorNeutralForeground3,
  },
  popoverContent: {
    display: 'flex',
    flexDirection: 'column',
    gap: '10px',
    minWidth: '300px',
    maxWidth: '380px',
    maxHeight: '470px',
    overflowY: 'auto',
  },
  colPrefRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '6px',
    padding: '2px 0',
  },
  alignBtns: {
    display: 'flex',
    alignItems: 'center',
    gap: '2px',
  },
});

type VirtualItem<T> =
  | { kind: 'group'; summary: DataTableGroupSummary }
  | { kind: 'row'; rowId: string; data: T; zebraIdx: number };

export function DataTable<T extends { id: string }>({
  rows,
  columns,
  searchPlaceholder = 'Buscar en la tabla…',
  getSearchText,
  topActions,
  filterPopoverContent,
  activeFilterCount = 0,
  quickFilterTags,
  groupByOptions,
  groupBy = 'none',
  onGroupByChange,
  getGroupValue,
  summarizeGroup,
  hiddenColumns = [],
  onToggleColumn,
  columnAligns = {},
  onChangeColumnAlign,
  columnWidths = {},
  onResizeColumn,
  cargoMode,
  onCargoModeChange,
  settingsPopoverExtra,
  isRowMuted,
  zebraRows: zebraRowsProp,
  enableSelection = false,
  selectedIds = [],
  onSelectionChange,
  onEditRow,
  onCopyRow,
  onDeleteRow,
  canEdit = false,
  footerTotalLabel = 'Total general',
  footerTotalValue,
  emptyTitle = 'Sin registros para mostrar',
  emptyDescription = 'Ajuste los filtros o agregue un nuevo registro.',
  maxHeight,
  rowHeight = 36,
  searchValue,
  onSearchChange,
  disableClientSearchFilter = false,
  sorting: sortingProp,
  onSortingChange: onSortingChangeProp,
  manualSorting = false,
  footerLeftExtra,
}: DataTableProps<T>) {
  const styles = useStyles();
  const scrollRef = useRef<HTMLDivElement>(null);
  const storeZebraRows = useAppStore((s) => s.zebraRows);
  const zebraRows = zebraRowsProp ?? storeZebraRows;

  const [internalSorting, setInternalSorting] = useState<SortingState>([]);
  const [internalSearch, setInternalSearch] = useState('');
  const [collapsedGroups, setCollapsedGroups] = useState<Record<string, boolean>>({});

  const sorting = sortingProp ?? internalSorting;
  const handleSortingChange = (updater: Updater<SortingState>) => {
    const next = typeof updater === 'function' ? updater(sorting) : updater;
    if (onSortingChangeProp) onSortingChangeProp(next);
    else setInternalSorting(next);
  };

  const search = searchValue ?? internalSearch;
  const setSearch = onSearchChange ?? setInternalSearch;

  const filteredRows = useMemo(() => {
    if (disableClientSearchFilter) return rows;
    const q = search.trim().toLowerCase();
    if (!q || !getSearchText) return rows;
    return rows.filter((r) => getSearchText(r).toLowerCase().includes(q));
  }, [rows, search, getSearchText, disableClientSearchFilter]);

  const hiddenSet = useMemo(() => new Set(hiddenColumns), [hiddenColumns]);

  const visibleColumns = useMemo(() => {
    return columns.filter((col) => {
      const id = col.id ?? ('accessorKey' in col ? String(col.accessorKey) : '');
      const meta = col.meta as DataTableColumnMeta | undefined;
      if (meta?.isCargo && cargoMode && cargoMode !== 'column') return false;
      return !hiddenSet.has(id);
    });
  }, [columns, hiddenSet, cargoMode]);

  const table = useLegacyTable({
    data: filteredRows,
    columns: visibleColumns,
    state: { sorting },
    onSortingChange: handleSortingChange,
    manualSorting,
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
  });

  const sortedRowModels = table.getRowModel().rows;

  const flatItems = useMemo<VirtualItem<T>[]>(() => {
    if (!groupBy || groupBy === 'none' || !getGroupValue) {
      return sortedRowModels.map((r, idx) => ({
        kind: 'row',
        rowId: r.id,
        data: r.original,
        zebraIdx: idx,
      }));
    }
    const buckets = new Map<string, typeof sortedRowModels>();
    for (const r of sortedRowModels) {
      const g = getGroupValue(r.original) || 'Sin clasificar';
      const arr = buckets.get(g) ?? [];
      arr.push(r);
      buckets.set(g, arr);
    }
    const out: VirtualItem<T>[] = [];
    for (const [key, groupRows] of buckets.entries()) {
      const items = groupRows.map((gr) => gr.original);
      const summary: DataTableGroupSummary = summarizeGroup
        ? summarizeGroup(key, items)
        : { groupKey: key, label: key, count: items.length, detailText: `${items.length} registros` };
      out.push({ kind: 'group', summary });
      if (!collapsedGroups[key]) {
        groupRows.forEach((gr, idx) => {
          out.push({ kind: 'row', rowId: gr.id, data: gr.original, zebraIdx: idx });
        });
      }
    }
    return out;
  }, [sortedRowModels, groupBy, getGroupValue, summarizeGroup, collapsedGroups]);

  const virtualizer = useVirtualizer({
    count: flatItems.length,
    getScrollElement: () => scrollRef.current,
    estimateSize: (index) => (flatItems[index]?.kind === 'group' ? 32 : rowHeight),
    overscan: 12,
  });

  const hasActionsColumn = Boolean(onEditRow || onCopyRow || onDeleteRow);
  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds]);
  const allSelected =
    enableSelection && filteredRows.length > 0 && filteredRows.every((r) => selectedSet.has(r.id));

  const toggleAllSelection = () => {
    if (!onSelectionChange) return;
    if (allSelected) onSelectionChange([]);
    else onSelectionChange(filteredRows.map((r) => r.id));
  };

  const toggleRowSelection = (id: string) => {
    if (!onSelectionChange) return;
    if (selectedSet.has(id)) onSelectionChange(selectedIds.filter((x) => x !== id));
    else onSelectionChange([...selectedIds, id]);
  };

  const startResize = (e: React.MouseEvent, colId: string, startWidth: number) => {
    e.preventDefault();
    e.stopPropagation();
    const startX = e.clientX;
    const onMove = (ev: MouseEvent) => {
      const delta = ev.clientX - startX;
      const next = Math.max(58, Math.round(startWidth + delta));
      onResizeColumn?.(colId, next);
    };
    const onUp = () => {
      window.removeEventListener('mousemove', onMove);
      window.removeEventListener('mouseup', onUp);
    };
    window.addEventListener('mousemove', onMove);
    window.addEventListener('mouseup', onUp);
  };

  const getColWidth = (colId: string, defaultWidth = 130) => columnWidths[colId] ?? defaultWidth;

  const totalContentWidth = useMemo(() => {
    let sum = enableSelection ? 38 : 0;
    for (const col of visibleColumns) {
      const colId = col.id ?? ('accessorKey' in col ? String(col.accessorKey) : '');
      const meta = col.meta as DataTableColumnMeta | undefined;
      sum += getColWidth(colId, meta?.defaultWidth ?? 130);
    }
    if (hasActionsColumn) sum += 102;
    return sum;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [visibleColumns, columnWidths, enableSelection, hasActionsColumn]);

  const showSettingsGear = Boolean(onToggleColumn || settingsPopoverExtra);

  return (
    <div className={styles.root}>
      {/* Barra superior: agrupación/filtros izquierda, acciones + tuerquita alineada derecha */}
      <div className={styles.topBar}>
        <div className={styles.leftControls}>
          {groupByOptions && onGroupByChange && (
            <Dropdown
              size="small"
              aria-label="Agrupar por"
              value={groupByOptions.find((o) => o.value === groupBy)?.label ?? 'Sin agrupar'}
              selectedOptions={[groupBy]}
              onOptionSelect={(_, d) => d.optionValue && onGroupByChange(d.optionValue)}
              style={{ minWidth: '175px' }}
            >
              {groupByOptions.map((opt) => (
                <Option key={opt.value} value={opt.value}>
                  {opt.label}
                </Option>
              ))}
            </Dropdown>
          )}

          {filterPopoverContent && (
            <Popover withArrow positioning="below-start">
              <PopoverTrigger disableButtonEnhancement>
                <Button size="small" appearance={activeFilterCount > 0 ? 'primary' : 'outline'} icon={<FilterRegular />}>
                  {activeFilterCount > 0 ? `Filtros (${activeFilterCount})` : 'Filtros'}
                </Button>
              </PopoverTrigger>
              <PopoverSurface>
                <div className={styles.popoverContent}>{filterPopoverContent}</div>
              </PopoverSurface>
            </Popover>
          )}
        </div>

        <div className={styles.rightControls}>
          {topActions}
          {showSettingsGear && (
            <Popover withArrow positioning="below-end">
              <PopoverTrigger disableButtonEnhancement>
                <Tooltip content="Configurar vista de tabla, vacantes, indicadores y columnas" relationship="label">
                  <Button size="small" appearance="subtle" icon={<SettingsRegular />} aria-label="Configuración de tabla" />
                </Tooltip>
              </PopoverTrigger>
              <PopoverSurface>
                <div className={styles.popoverContent}>
                  {settingsPopoverExtra}
                  {cargoMode && onCargoModeChange && (
                    <>
                      <Text weight="semibold" size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                        Visualización del campo Cargo
                      </Text>
                      <RadioGroup
                        value={cargoMode}
                        onChange={(_, d) => onCargoModeChange(d.value as CargoDisplayMode)}
                      >
                        <Radio value="column" label="Columna propia" />
                        <Radio value="under-name" label="Bajo el nombre" />
                        <Radio value="hidden" label="Oculto total" />
                      </RadioGroup>
                      <Divider />
                    </>
                  )}
                  {onToggleColumn && (
                    <>
                      <Text weight="semibold" size={300}>
                        Columnas y alineación
                      </Text>
                      {columns.map((col) => {
                        const colId = col.id ?? ('accessorKey' in col ? String(col.accessorKey) : '');
                        const meta = col.meta as DataTableColumnMeta | undefined;
                        const label = meta?.label ?? colId;
                        const visible = !hiddenSet.has(colId);
                        const align = columnAligns[colId] ?? meta?.align ?? 'left';
                        return (
                          <div key={colId} className={styles.colPrefRow}>
                            <Checkbox
                              checked={visible}
                              label={label}
                              onChange={() => onToggleColumn(colId)}
                            />
                            {onChangeColumnAlign && (
                              <div className={styles.alignBtns}>
                                <Button
                                  size="small"
                                  appearance={align === 'left' ? 'secondary' : 'subtle'}
                                  icon={<TextAlignLeftRegular />}
                                  onClick={() => onChangeColumnAlign(colId, 'left')}
                                  aria-label="Alinear izquierda"
                                />
                                <Button
                                  size="small"
                                  appearance={align === 'center' ? 'secondary' : 'subtle'}
                                  icon={<TextAlignCenterRegular />}
                                  onClick={() => onChangeColumnAlign(colId, 'center')}
                                  aria-label="Centrar"
                                />
                                <Button
                                  size="small"
                                  appearance={align === 'right' ? 'secondary' : 'subtle'}
                                  icon={<TextAlignRightRegular />}
                                  onClick={() => onChangeColumnAlign(colId, 'right')}
                                  aria-label="Alinear derecha"
                                />
                              </div>
                            )}
                          </div>
                        );
                      })}
                    </>
                  )}
                </div>
              </PopoverSurface>
            </Popover>
          )}
        </div>
      </div>

      {/* Búsqueda debajo de los botones + etiquetas separadas de filtros activos */}
      {(getSearchText || quickFilterTags) && (
        <div className={styles.searchBarRow}>
          {getSearchText && (
            <Input
              size="small"
              contentBefore={<SearchRegular />}
              value={search}
              onChange={(_, d) => setSearch(d.value)}
              placeholder={searchPlaceholder}
              style={{ width: '310px', maxWidth: '100%' }}
            />
          )}
          {quickFilterTags && (
            <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
              {quickFilterTags}
            </div>
          )}
        </div>
      )}

      {/* Contenedor virtualizado con ancho completo para scroll horizontal limpio */}
      <div className={styles.tableShell} style={maxHeight ? { maxHeight } : undefined}>
        <div ref={scrollRef} className={styles.scrollArea}>
          <div
            className={styles.headerRow}
            style={{ minWidth: '100%', width: `${totalContentWidth}px` }}
          >
            {enableSelection && (
              <div className={styles.headerCell} style={{ width: 38, justifyContent: 'center' }}>
                <Checkbox checked={allSelected} onChange={toggleAllSelection} aria-label="Seleccionar todo" />
              </div>
            )}
            {table.getHeaderGroups().map((hg) =>
              hg.headers.map((header) => {
                const colId = header.column.id;
                const meta = header.column.columnDef.meta as DataTableColumnMeta | undefined;
                const width = getColWidth(colId, meta?.defaultWidth ?? 130);
                const align = columnAligns[colId] ?? meta?.align ?? 'left';
                const sorted = header.column.getIsSorted();
                return (
                  <div
                    key={header.id}
                    className={styles.headerCell}
                    style={{ width, flexGrow: meta?.isName || meta?.isCargo ? 1 : 0 }}
                  >
                    <button
                      type="button"
                      className={styles.headerBtn}
                      style={{
                        justifyContent:
                          align === 'right' ? 'flex-end' : align === 'center' ? 'center' : 'flex-start',
                      }}
                      onClick={header.column.getToggleSortingHandler()}
                    >
                      <span style={{ overflow: 'hidden', textOverflow: 'ellipsis' }}>
                        {flexRender(header.column.columnDef.header, header.getContext())}
                      </span>
                      {sorted === 'asc' && <ArrowSortUpLinesRegular fontSize={13} />}
                      {sorted === 'desc' && <ArrowSortDownLinesRegular fontSize={13} />}
                    </button>
                    {onResizeColumn && (
                      <div
                        className={styles.resizer}
                        onMouseDown={(e) => startResize(e, colId, width)}
                        title="Arrastrar para redimensionar columna"
                      />
                    )}
                  </div>
                );
              })
            )}
            {hasActionsColumn && (
              <div
                className={styles.headerCell}
                style={{
                  width: 102,
                  position: 'sticky',
                  right: 0,
                  marginLeft: 'auto',
                  backgroundColor: tokens.colorNeutralBackground3,
                  borderLeftWidth: '1px',
                  borderLeftStyle: 'solid',
                  borderLeftColor: tokens.colorNeutralStroke2,
                  borderRightWidth: 0,
                  justifyContent: 'flex-end',
                  zIndex: 6,
                }}
              >
                Acciones
              </div>
            )}
          </div>

          {flatItems.length === 0 ? (
            <div className={styles.emptyState}>
              <Text weight="semibold" size={400}>
                {emptyTitle}
              </Text>
              <Text size={200}>{emptyDescription}</Text>
            </div>
          ) : (
            <div
              style={{
                height: `${virtualizer.getTotalSize()}px`,
                minWidth: '100%',
                width: `${totalContentWidth}px`,
                position: 'relative',
              }}
            >
              {virtualizer.getVirtualItems().map((vItem) => {
                const entry = flatItems[vItem.index];
                if (!entry) return null;

                if (entry.kind === 'group') {
                  const collapsed = Boolean(collapsedGroups[entry.summary.groupKey]);
                  return (
                    <div
                      key={`g-${entry.summary.groupKey}`}
                      className={styles.groupRow}
                      style={{
                        position: 'absolute',
                        top: 0,
                        left: 0,
                        width: '100%',
                        height: `${vItem.size}px`,
                        transform: `translateY(${vItem.start}px)`,
                      }}
                      onClick={() =>
                        setCollapsedGroups((prev) => ({
                          ...prev,
                          [entry.summary.groupKey]: !prev[entry.summary.groupKey],
                        }))
                      }
                    >
                      <span
                        style={{
                          position: 'sticky',
                          left: 12,
                          display: 'inline-flex',
                          alignItems: 'center',
                          gap: '6px',
                          whiteSpace: 'nowrap',
                        }}
                      >
                        {collapsed ? <ChevronRightRegular /> : <ChevronDownRegular />}
                        <span>{entry.summary.label}</span>
                        <span style={{ color: tokens.colorNeutralForeground3, fontWeight: 400 }}>
                          · {entry.summary.detailText}
                        </span>
                      </span>
                      {entry.summary.totalText && (
                        <span
                          className="tabular-nums"
                          style={{ position: 'sticky', right: 12, whiteSpace: 'nowrap' }}
                        >
                          {entry.summary.totalText}
                        </span>
                      )}
                    </div>
                  );
                }

                const rowObj = table.getRowModel().rowsById[entry.rowId];
                if (!rowObj) return null;
                const isSelected = selectedSet.has(entry.data.id);
                const muted = Boolean(isRowMuted?.(entry.data));
                const zebra = zebraRows && !muted && !isSelected && entry.zebraIdx % 2 === 1;

                const rowClasses = [
                  styles.dataRow,
                  zebra ? styles.zebraRow : '',
                  muted ? styles.mutedRow : '',
                ]
                  .filter(Boolean)
                  .join(' ');

                const actionsBg = isSelected
                  ? tokens.colorBrandBackground2
                  : muted
                    ? tokens.colorNeutralBackground3
                    : zebra
                      ? tokens.colorNeutralBackground2
                      : tokens.colorNeutralBackground1;

                return (
                  <div
                    key={entry.data.id}
                    className={rowClasses}
                    style={{
                      position: 'absolute',
                      top: 0,
                      left: 0,
                      width: '100%',
                      height: `${vItem.size}px`,
                      transform: `translateY(${vItem.start}px)`,
                      backgroundColor: isSelected ? tokens.colorBrandBackground2 : undefined,
                    }}
                  >
                    {enableSelection && (
                      <div className={styles.cell} style={{ width: 38, justifyContent: 'center' }}>
                        <Checkbox
                          checked={isSelected}
                          onChange={() => toggleRowSelection(entry.data.id)}
                          aria-label="Seleccionar fila"
                        />
                      </div>
                    )}
                    {rowObj.getVisibleCells().map((cell) => {
                      const colId = cell.column.id;
                      const meta = cell.column.columnDef.meta as DataTableColumnMeta | undefined;
                      const width = getColWidth(colId, meta?.defaultWidth ?? 130);
                      const align = columnAligns[colId] ?? meta?.align ?? 'left';
                      return (
                        <div
                          key={cell.id}
                          className={styles.cell}
                          style={{
                            width,
                            flexGrow: meta?.isName || meta?.isCargo ? 1 : 0,
                            justifyContent:
                              align === 'right' ? 'flex-end' : align === 'center' ? 'center' : 'flex-start',
                          }}
                        >
                          {flexRender(cell.column.columnDef.cell, cell.getContext())}
                        </div>
                      );
                    })}
                    {hasActionsColumn && (
                      <div
                        className={styles.actionsSticky}
                        style={{ width: 102, backgroundColor: actionsBg }}
                      >
                        {onEditRow && canEdit && (
                          <Tooltip content="Editar" relationship="label">
                            <Button
                              size="small"
                              appearance="subtle"
                              icon={<EditRegular fontSize={15} />}
                              onClick={() => onEditRow(entry.data)}
                              aria-label="Editar"
                            />
                          </Tooltip>
                        )}
                        {onCopyRow && canEdit && (
                          <Tooltip content="Duplicar" relationship="label">
                            <Button
                              size="small"
                              appearance="subtle"
                              icon={<CopyRegular fontSize={15} />}
                              onClick={() => onCopyRow(entry.data)}
                              aria-label="Duplicar"
                            />
                          </Tooltip>
                        )}
                        {onDeleteRow && canEdit && (
                          <Tooltip content="Eliminar" relationship="label">
                            <Button
                              size="small"
                              appearance="subtle"
                              icon={<DeleteRegular fontSize={15} style={{ color: tokens.colorPaletteRedForeground1 }} />}
                              onClick={() => onDeleteRow(entry.data)}
                              aria-label="Eliminar"
                            />
                          </Tooltip>
                        )}
                      </div>
                    )}
                  </div>
                );
              })}
            </div>
          )}
        </div>

        {/* Pie con conteo de filtrados y total */}
        <div className={styles.footer}>
          <span style={{ color: tokens.colorNeutralForeground2, display: 'inline-flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
            <span>
              Mostrando <strong className="tabular-nums">{filteredRows.length}</strong> de{' '}
              <span className="tabular-nums">{rows.length}</span> registros
              {selectedIds.length > 0 && ` · ${selectedIds.length} seleccionados`}
            </span>
            {footerLeftExtra}
          </span>
          {footerTotalValue && (
            <span>
              <span style={{ color: tokens.colorNeutralForeground3, marginRight: '8px' }}>
                {footerTotalLabel}:
              </span>
              <strong className="mono-num">{footerTotalValue}</strong>
            </span>
          )}
        </div>
      </div>
    </div>
  );
}
