import { useMemo, useState } from 'react';
import {
  Button,
  Card,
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
  Text,
  tokens,
} from '@fluentui/react-components';
import {
  AddRegular,
  ArrowDownRegular,
  ArrowUpRegular,
  DeleteRegular,
  EditRegular,
  SettingsRegular,
} from '@fluentui/react-icons';
import { EChartPanel } from '../components/EChartPanel';
import {
  useCatalogsQuery,
  useDashboardSummaryQuery,
  useDashboardWidgetsQuery,
  useMonthsQuery,
  useSalaryScalesQuery,
  useSaveDashboardMutation,
} from '../api/hooks';
import type { DashboardFilter, DashboardWidget } from '../api/types';
import { useAppStore, type DashboardColorPreset } from '../store/useAppStore';
import { resolveAccentRgb, resolveAccentSwatch } from '../theme/fluentTheme';
import { formatCubanCents, formatCubanCentsCompact, formatIntegerLocale } from '../utils/format';

const useStyles = makeStyles({
  page: {
    display: 'flex',
    flexDirection: 'column',
    gap: '16px',
    overflowY: 'auto',
    height: '100%',
    paddingRight: '4px',
  },
  header: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '12px',
    flexWrap: 'wrap',
  },
  kpiGrid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fit, minmax(210px, 1fr))',
    gap: '12px',
  },
  kpiCard: {
    padding: '14px 16px',
    borderRadius: '8px',
    cursor: 'pointer',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground1,
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    transition: 'transform 140ms ease, border-color 140ms ease',
    ':hover': {
      borderTopColor: tokens.colorBrandStroke1,
      borderRightColor: tokens.colorBrandStroke1,
      borderBottomColor: tokens.colorBrandStroke1,
      borderLeftColor: tokens.colorBrandStroke1,
      transform: 'translateY(-1px)',
    },
  },
  chartsGrid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fit, minmax(390px, 1fr))',
    gap: '14px',
  },
  chartCard: {
    padding: '14px 16px',
    borderRadius: '8px',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground2,
    display: 'flex',
    flexDirection: 'column',
    gap: '8px',
  },
  widgetRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '8px',
    padding: '8px 10px',
    borderRadius: '6px',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground1,
  },
  emptyCard: {
    padding: '28px',
    borderRadius: '8px',
    border: `1px dashed ${tokens.colorNeutralStroke1}`,
    textAlign: 'center',
    display: 'flex',
    flexDirection: 'column',
    gap: '8px',
    alignItems: 'center',
  },
});

export function DashboardPage({ effectiveMode }: { effectiveMode: 'light' | 'dark' }) {
  const styles = useStyles();
  const {
    sessionUser,
    dashboardMonthId,
    setDashboardMonthId,
    setActiveMonthId,
    setActiveRoute,
    setPlantillaQuickFilter,
    accentPreset,
    dashboardColorPreset,
    setDashboardColorPreset,
    pushBanner,
  } = useAppStore();
  const isAdmin = sessionUser?.role === 'admin';

  const { data: months = [] } = useMonthsQuery();
  const selectedMonthId = months.some((m) => m.monthId === dashboardMonthId)
    ? dashboardMonthId
    : months[0]?.monthId ?? '';

  const [filterEstamento, setFilterEstamento] = useState('');
  const [filterGrupo, setFilterGrupo] = useState('');
  const [filterCargo, setFilterCargo] = useState('');
  const [filterPlaza, setFilterPlaza] = useState('');
  const [filterSearch, setFilterSearch] = useState('');

  const dashboardFilter = useMemo<DashboardFilter | undefined>(() => {
    const f: DashboardFilter = {};
    if (filterEstamento.trim()) f.estamentos = [filterEstamento.trim()];
    if (filterGrupo.trim()) f.grupos = [filterGrupo.trim()];
    if (filterCargo.trim()) f.cargos = [filterCargo.trim()];
    if (filterPlaza.trim()) f.plazas = [filterPlaza.trim()];
    if (filterSearch.trim()) f.search = filterSearch.trim();
    return Object.keys(f).length > 0 ? f : undefined;
  }, [filterEstamento, filterGrupo, filterCargo, filterPlaza, filterSearch]);

  const { data: catalogs = [] } = useCatalogsQuery();
  const { data: scales = [] } = useSalaryScalesQuery();
  const { data: widgets = [] } = useDashboardWidgetsQuery();
  const { data: summary, error: summaryError } = useDashboardSummaryQuery(selectedMonthId, dashboardFilter);
  const saveDashboard = useSaveDashboardMutation();

  const estamentoOpts = useMemo(
    () => catalogs.filter((c) => c.catalogKey === 'estamentos' && c.active),
    [catalogs]
  );
  const activeFilterSummary = useMemo(() => {
    const parts: string[] = [];
    if (filterEstamento) parts.push(`Área: ${filterEstamento}`);
    if (filterGrupo) parts.push(`Grupo: ${filterGrupo}`);
    if (filterCargo.trim()) parts.push(`Cargo: ${filterCargo.trim()}`);
    if (filterPlaza.trim()) parts.push(`Plaza: ${filterPlaza.trim()}`);
    if (filterSearch.trim()) parts.push(`Búsqueda: "${filterSearch.trim()}"`);
    return parts;
  }, [filterEstamento, filterGrupo, filterCargo, filterPlaza, filterSearch]);

  const [editorOpen, setEditorOpen] = useState(false);
  const [draftTitle, setDraftTitle] = useState('');
  const [draftKind, setDraftKind] = useState<'kpi' | 'chart'>('kpi');
  const [draftMetric, setDraftMetric] = useState<DashboardWidget['metric']>('sum');
  const [draftGroupBy, setDraftGroupBy] =
    useState<NonNullable<DashboardWidget['groupBy']>>('estamento');
  const [draftChartType, setDraftChartType] =
    useState<NonNullable<DashboardWidget['chartType']>>('bar');

  const kpis = useMemo(() => widgets.filter((w) => w.kind === 'kpi'), [widgets]);
  const charts = useMemo(() => widgets.filter((w) => w.kind === 'chart'), [widgets]);

  const kpiValueMap = useMemo(() => {
    const map = new Map<string, number>();
    for (const item of summary?.kpis ?? []) {
      map.set(item.widgetId, item.value);
    }
    return map;
  }, [summary]);

  const chartPointsMap = useMemo(() => {
    const map = new Map<string, Array<{ label: string; value: number; rawValue: number }>>();
    for (const item of summary?.charts ?? []) {
      map.set(item.widgetId, item.points);
    }
    return map;
  }, [summary]);

  const activeMonthObj = months.find((m) => m.monthId === selectedMonthId);
  const textColor = effectiveMode === 'dark' ? '#e2e8f0' : '#1e293b';
  const mutedColor = effectiveMode === 'dark' ? '#94a3b8' : '#64748b';
  const gridLineColor =
    effectiveMode === 'dark' ? 'rgba(148,163,184,0.16)' : 'rgba(15,23,42,0.08)';

  const handleKpiClick = (kpi: DashboardWidget) => {
    if (!selectedMonthId) return;
    setActiveMonthId(selectedMonthId);
    if (kpi.metric === 'vacantes') {
      setPlantillaQuickFilter({ key: 'plazaOcupada', value: 'false', label: 'Solo vacantes' });
    } else if (kpi.metric === 'mision') {
      setPlantillaQuickFilter({ key: 'vinculo', value: 'Misión', label: 'En misión' });
    } else if (kpi.metric === 'pluriempleo') {
      setPlantillaQuickFilter({ key: 'vinculo', value: 'Pluriempleo', label: 'Pluriempleo' });
    } else {
      setPlantillaQuickFilter(null);
    }
    setActiveRoute('plantilla');
  };

  const accentHex = resolveAccentSwatch(accentPreset);
  const accentRgb = resolveAccentRgb(accentPreset);
  const chartPalette = useMemo(() => {
    if (dashboardColorPreset === 'clinical') {
      return ['#0f766e', '#0d9488', '#15803d', '#0284c7', '#4f46e5', '#64748b'];
    }
    if (dashboardColorPreset === 'ocean') {
      return ['#0067c0', '#0284c7', '#0e7490', '#2563eb', '#38bdf8', '#475569'];
    }
    if (dashboardColorPreset === 'contrast') {
      return effectiveMode === 'dark'
        ? ['#38bdf8', '#fbbf24', '#4ade80', '#f472b6', '#c084fc', '#fb7185']
        : ['#0f172a', '#b91c1c', '#15803d', '#1d4ed8', '#7e22ce', '#b45309'];
    }
    return [accentHex, '#0284c7', '#0f766e', '#6366f1', '#15803d', '#d97706'];
  }, [accentHex, dashboardColorPreset, effectiveMode]);

  const buildChartOption = (w: DashboardWidget) => {
    const points = chartPointsMap.get(w.id) ?? [];
    const labels = points.map((p) => p.label);
    const values = points.map((p) => p.value);
    const isMoney = w.metric === 'sum' || w.metric === 'avg';
    const primaryColor = chartPalette[0] ?? accentHex;

    if (w.chartType === 'pie') {
      return {
        color: chartPalette,
        tooltip: { trigger: 'item' },
        legend: { bottom: 0, textStyle: { color: mutedColor, fontSize: 11 } },
        series: [
          {
            type: 'pie',
            radius: ['42%', '70%'],
            center: ['50%', '43%'],
            itemStyle: {
              borderRadius: 4,
              borderWidth: 1,
              borderColor: effectiveMode === 'dark' ? '#1e293b' : '#ffffff',
            },
            label: { color: textColor, fontSize: 11 },
            data: points.map((p) => ({ name: p.label, value: p.value })),
          },
        ],
      };
    }

    return {
      color: chartPalette,
      tooltip: {
        trigger: 'axis',
        valueFormatter: (val: unknown) =>
          isMoney
            ? formatCubanCents(Math.round(Number(val) * 100), true)
            : formatIntegerLocale(Number(val)),
      },
      grid: { left: 16, right: 16, top: 18, bottom: 26, containLabel: true },
      xAxis: {
        type: 'category',
        data: labels,
        axisLabel: { color: mutedColor, fontSize: 11, rotate: labels.length > 6 ? 24 : 0 },
        axisLine: { lineStyle: { color: gridLineColor } },
      },
      yAxis: {
        type: 'value',
        axisLabel: { color: mutedColor, fontSize: 11 },
        splitLine: { lineStyle: { color: gridLineColor } },
      },
      series: [
        {
          type: w.chartType === 'line' ? 'line' : 'bar',
          smooth: true,
          data: values,
          itemStyle: { color: primaryColor, borderRadius: w.chartType === 'line' ? 0 : [4, 4, 0, 0] },
          lineStyle: { width: 2.5, color: primaryColor },
          areaStyle:
            w.chartType === 'line'
              ? {
                  color:
                    dashboardColorPreset === 'accent'
                      ? `rgba(${accentRgb}, 0.16)`
                      : `${primaryColor}28`,
                }
              : undefined,
        },
      ],
    };
  };

  const handleSaveWidgets = async (next: DashboardWidget[]) => {
    try {
      await saveDashboard.mutateAsync(next);
    } catch (err) {
      pushBanner({
        intent: 'error',
        title: 'No se pudo guardar el dashboard',
        body: err instanceof Error ? err.message : 'Error guardando widgets.',
      });
    }
  };

  const handleAddWidget = async () => {
    if (!draftTitle.trim()) return;
    const next: DashboardWidget[] = [
      ...widgets,
      {
        id: `wdg-${Date.now()}`,
        kind: draftKind,
        title: draftTitle.trim(),
        subtitle: draftKind === 'kpi' ? 'Indicador personalizado' : `Agrupado por ${draftGroupBy}`,
        metric: draftMetric,
        columnKey: draftMetric === 'sum' || draftMetric === 'avg' ? 'total_calculado' : 'ci',
        groupBy: draftKind === 'chart' ? draftGroupBy : undefined,
        chartType: draftKind === 'chart' ? draftChartType : undefined,
        sortOrder: (widgets.length + 1) * 10,
      },
    ];
    await handleSaveWidgets(next);
    setDraftTitle('');
  };

  const moveWidget = async (idx: number, dir: -1 | 1) => {
    const next = [...widgets];
    const target = idx + dir;
    if (target < 0 || target >= next.length) return;
    [next[idx], next[target]] = [next[target], next[idx]];
    await handleSaveWidgets(next);
  };

  const removeWidget = async (id: string) => {
    await handleSaveWidgets(widgets.filter((w) => w.id !== id));
  };

  return (
    <div className={styles.page}>
      <div className={styles.header}>
        <div>
          <Text size={600} weight="semibold" style={{ display: 'block' }}>
            Dashboard
          </Text>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
            Resumen ejecutivo calculado desde SQLite · {activeMonthObj?.label ?? 'Sin meses creados'}{' '}
            {activeMonthObj ? (activeMonthObj.closed ? '· Cerrado' : '· Abierto') : ''}
          </Text>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
          <Dropdown
            size="small"
            aria-label="Mes del dashboard"
            value={activeMonthObj?.label ?? 'Sin mes disponible'}
            selectedOptions={selectedMonthId ? [selectedMonthId] : []}
            onOptionSelect={(_, d) => d.optionValue && setDashboardMonthId(d.optionValue)}
            style={{ minWidth: '175px' }}
          >
            {months.map((m) => (
              <Option key={m.monthId} value={m.monthId} text={m.label}>
                {m.label} ({m.period}){m.closed ? ' · Cerrado' : ''}
              </Option>
            ))}
          </Dropdown>

          {isAdmin && (
            <Button
              size="small"
              appearance="outline"
              icon={<SettingsRegular />}
              onClick={() => setEditorOpen(true)}
            >
              Editar dashboard
            </Button>
          )}
        </div>
      </div>

      {months.length > 0 && (
        <div
          style={{
            display: 'flex',
            alignItems: 'center',
            gap: '8px',
            flexWrap: 'wrap',
            padding: '8px 10px',
            borderRadius: '6px',
            border: `1px solid ${tokens.colorNeutralStroke2}`,
            backgroundColor: tokens.colorNeutralBackground2,
          }}
        >
          <Dropdown
            size="small"
            placeholder="Área: Todas"
            value={filterEstamento || 'Todas las áreas'}
            selectedOptions={[filterEstamento || '__all']}
            onOptionSelect={(_, d) =>
              setFilterEstamento(d.optionValue === '__all' ? '' : String(d.optionValue ?? ''))
            }
            style={{ minWidth: '155px' }}
          >
            <Option value="__all">Todas las áreas</Option>
            {estamentoOpts.map((e) => (
              <Option key={e.id} value={e.label}>
                {e.label}
              </Option>
            ))}
          </Dropdown>
          <Dropdown
            size="small"
            placeholder="Grupo: Todos"
            value={filterGrupo || 'Todos los grupos'}
            selectedOptions={[filterGrupo || '__all']}
            onOptionSelect={(_, d) =>
              setFilterGrupo(d.optionValue === '__all' ? '' : String(d.optionValue ?? ''))
            }
            style={{ minWidth: '130px' }}
          >
            <Option value="__all">Todos los grupos</Option>
            {scales.map((s) => (
              <Option key={s.grupo} value={s.grupo}>
                {s.grupo}
              </Option>
            ))}
          </Dropdown>
          <Input
            size="small"
            placeholder="Cargo exacto…"
            value={filterCargo}
            onChange={(_, d) => setFilterCargo(d.value)}
            style={{ width: '145px' }}
          />
          <Input
            size="small"
            placeholder="Plaza exacta…"
            value={filterPlaza}
            onChange={(_, d) => setFilterPlaza(d.value)}
            style={{ width: '130px' }}
          />
          <Input
            size="small"
            placeholder="Buscar trabajador / CI…"
            value={filterSearch}
            onChange={(_, d) => setFilterSearch(d.value)}
            style={{ width: '175px' }}
          />
          {activeFilterSummary.length > 0 && (
            <Button
              size="small"
              appearance="subtle"
              onClick={() => {
                setFilterEstamento('');
                setFilterGrupo('');
                setFilterCargo('');
                setFilterPlaza('');
                setFilterSearch('');
              }}
            >
              Limpiar filtros
            </Button>
          )}
          {summary && (
            <Text
              size={100}
              style={{ marginLeft: 'auto', color: tokens.colorNeutralForeground3 }}
              className="tabular-nums"
            >
              {activeFilterSummary.length > 0
                ? `Filtros activos (${summary.workerCount} de ${summary.totalWorkerCount} plazas)`
                : `${summary.workerCount} plazas del mes`}
            </Text>
          )}
        </div>
      )}

      {activeFilterSummary.length > 0 && (
        <MessageBar intent="info">
          <MessageBarBody>
            Mostrando indicadores filtrados por: {activeFilterSummary.join(' · ')}
          </MessageBarBody>
        </MessageBar>
      )}

      {summaryError && (
        <MessageBar intent="error">
          <MessageBarBody>
            {summaryError instanceof Error ? summaryError.message : 'Error calculando métricas.'}
          </MessageBarBody>
        </MessageBar>
      )}

      {months.length === 0 ? (
        <div className={styles.emptyCard}>
          <Text size={400} weight="semibold">
            No hay meses registrados todavía
          </Text>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
            Cree un mes desde la pestaña Meses o importe un libro Excel desde Administración para visualizar cifras reales.
          </Text>
        </div>
      ) : (
        <>
          <div className={styles.kpiGrid}>
            {kpis.map((kpi) => {
              const val = kpiValueMap.get(kpi.id) ?? 0;
              const isMoney = kpi.metric === 'sum' || kpi.metric === 'avg';
              return (
                <Card
                  key={kpi.id}
                  className={styles.kpiCard}
                  onClick={() => handleKpiClick(kpi)}
                  role="button"
                  tabIndex={0}
                  onKeyDown={(e) => e.key === 'Enter' && handleKpiClick(kpi)}
                  style={{ borderTop: `3px solid ${accentHex}` }}
                >
                  <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                    {kpi.title}
                  </Text>
                  <Text size={600} weight="semibold" className="tabular-nums">
                    {isMoney ? formatCubanCentsCompact(val) : formatIntegerLocale(val)}
                  </Text>
                  <Text size={100} style={{ color: tokens.colorNeutralForeground3 }}>
                    {kpi.subtitle}
                  </Text>
                </Card>
              );
            })}
          </div>

          {summary && summary.workerCount === 0 ? (
            <div className={styles.emptyCard}>
              <Text size={400} weight="semibold">
                {activeFilterSummary.length > 0
                  ? 'Sin trabajadores que coincidan con los filtros activos'
                  : 'Este mes aún no tiene trabajadores cargados'}
              </Text>
              <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                {activeFilterSummary.length > 0
                  ? 'Limpie o ajuste los filtros del encabezado para volver a visualizar los gráficos del mes.'
                  : `Los gráficos aparecerán automáticamente en cuanto registre o importe trabajadores en ${activeMonthObj?.label}.`}
              </Text>
            </div>
          ) : (
            <div className={styles.chartsGrid}>
              {charts.map((chart) => (
                <div key={chart.id} className={styles.chartCard}>
                  <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'baseline' }}>
                    <Text size={400} weight="semibold">
                      {chart.title}
                    </Text>
                    <Text size={100} style={{ color: tokens.colorNeutralForeground3 }}>
                      {chart.subtitle}
                    </Text>
                  </div>
                  <EChartPanel option={buildChartOption(chart)} height={265} />
                </div>
              ))}
            </div>
          )}
        </>
      )}

      {/* Modal de configuración de Dashboard (solo Admin) */}
      <Dialog open={editorOpen} onOpenChange={(_, d) => !d.open && setEditorOpen(false)}>
        <DialogSurface style={{ maxWidth: '640px', width: '92vw' }}>
          <DialogBody>
            <DialogTitle>Configurar Dashboard</DialogTitle>
            <DialogContent style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
              <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                Añada, reordene o elimine tarjetas KPI y gráficos. Los cambios se guardan en SQLite.
              </Text>

              <div
                style={{
                  display: 'grid',
                  gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))',
                  gap: '8px',
                  alignItems: 'end',
                }}
              >
                <Field label="Título">
                  <Input
                    value={draftTitle}
                    onChange={(_, d) => setDraftTitle(d.value)}
                    placeholder="Ej. Antigüedad total"
                  />
                </Field>
                <Field label="Tipo">
                  <Dropdown
                    value={draftKind === 'kpi' ? 'Tarjeta KPI' : 'Gráfico ECharts'}
                    selectedOptions={[draftKind]}
                    onOptionSelect={(_, d) =>
                      d.optionValue && setDraftKind(d.optionValue as 'kpi' | 'chart')
                    }
                  >
                    <Option value="kpi">Tarjeta KPI</Option>
                    <Option value="chart">Gráfico ECharts</Option>
                  </Dropdown>
                </Field>
                <Field label="Métrica">
                  <Dropdown
                    value={draftMetric}
                    selectedOptions={[draftMetric]}
                    onOptionSelect={(_, d) =>
                      d.optionValue && setDraftMetric(d.optionValue as DashboardWidget['metric'])
                    }
                  >
                    <Option value="sum">Suma CUP</Option>
                    <Option value="avg">Promedio CUP</Option>
                    <Option value="count">Conteo</Option>
                    <Option value="vacantes">Vacantes</Option>
                    <Option value="pluriempleo">Pluriempleo</Option>
                    <Option value="mision">Misión</Option>
                  </Dropdown>
                </Field>
                {draftKind === 'chart' && (
                  <>
                    <Field label="Agrupar por">
                      <Dropdown
                        value={draftGroupBy}
                        selectedOptions={[draftGroupBy]}
                        onOptionSelect={(_, d) =>
                          d.optionValue &&
                          setDraftGroupBy(
                            d.optionValue as NonNullable<DashboardWidget['groupBy']>
                          )
                        }
                      >
                        <Option value="estamento">Área</Option>
                        <Option value="estamento_con_cuadros">Área (Cuadros separados)</Option>
                        <Option value="categoria">Categoría</Option>
                        <Option value="grupo">Grupo</Option>
                        <Option value="vinculo">Vínculo</Option>
                      </Dropdown>
                    </Field>
                    <Field label="Gráfico">
                      <Dropdown
                        value={draftChartType}
                        selectedOptions={[draftChartType]}
                        onOptionSelect={(_, d) =>
                          d.optionValue &&
                          setDraftChartType(
                            d.optionValue as NonNullable<DashboardWidget['chartType']>
                          )
                        }
                      >
                        <Option value="bar">Barras</Option>
                        <Option value="line">Líneas</Option>
                        <Option value="pie">Pastel</Option>
                      </Dropdown>
                    </Field>
                  </>
                )}
              </div>

              <div style={{ display: 'flex', gap: '10px', flexWrap: 'wrap', alignItems: 'end' }}>
                <Button
                  appearance="primary"
                  size="small"
                  icon={<AddRegular />}
                  onClick={handleAddWidget}
                  disabled={!draftTitle.trim()}
                  style={{ width: 'fit-content' }}
                >
                  Añadir al dashboard
                </Button>
                <Field label="Paleta de gráficos (local)">
                  <Dropdown
                    size="small"
                    value={
                      dashboardColorPreset === 'clinical'
                        ? 'Clínico (Verde / Teal)'
                        : dashboardColorPreset === 'ocean'
                          ? 'Océano Windows'
                          : dashboardColorPreset === 'contrast'
                            ? 'Alto contraste'
                            : 'Seguir color de acento'
                    }
                    selectedOptions={[dashboardColorPreset]}
                    onOptionSelect={(_, d) =>
                      d.optionValue &&
                      setDashboardColorPreset(d.optionValue as DashboardColorPreset)
                    }
                    style={{ minWidth: '190px' }}
                  >
                    <Option value="accent">Seguir color de acento</Option>
                    <Option value="clinical">Clínico (Verde / Teal)</Option>
                    <Option value="ocean">Océano Windows</Option>
                    <Option value="contrast">Alto contraste</Option>
                  </Dropdown>
                </Field>
              </div>

              <div
                style={{
                  display: 'flex',
                  flexDirection: 'column',
                  gap: '6px',
                  maxHeight: '280px',
                  overflowY: 'auto',
                }}
              >
                {widgets.map((w, idx) => (
                  <div key={w.id} className={styles.widgetRow}>
                    <div>
                      <Text weight="semibold" size={300}>
                        {w.title}
                      </Text>
                      <Text
                        size={100}
                        style={{ display: 'block', color: tokens.colorNeutralForeground3 }}
                      >
                        {w.kind.toUpperCase()} · {w.metric}
                        {w.groupBy ? ` · por ${w.groupBy}` : ''}
                      </Text>
                    </div>
                    <div style={{ display: 'flex', gap: '4px' }}>
                      <Button
                        size="small"
                        appearance="subtle"
                        icon={<ArrowUpRegular />}
                        onClick={() => moveWidget(idx, -1)}
                        aria-label="Subir"
                      />
                      <Button
                        size="small"
                        appearance="subtle"
                        icon={<ArrowDownRegular />}
                        onClick={() => moveWidget(idx, 1)}
                        aria-label="Bajar"
                      />
                      <Button
                        size="small"
                        appearance="subtle"
                        icon={<DeleteRegular style={{ color: tokens.colorPaletteRedForeground1 }} />}
                        onClick={() => removeWidget(w.id)}
                        aria-label="Eliminar"
                      />
                    </div>
                  </div>
                ))}
              </div>
            </DialogContent>
            <DialogActions>
              <Button appearance="primary" icon={<EditRegular />} onClick={() => setEditorOpen(false)}>
                Listo
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </div>
  );
}
