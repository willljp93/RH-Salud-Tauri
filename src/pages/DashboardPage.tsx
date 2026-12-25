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
  useDashboardWidgetsQuery,
  useMonthsQuery,
  useSaveDashboardMutation,
  useWorkersQuery,
} from '../api/hooks';
import type { DashboardWidget, WorkerRecord } from '../api/types';
import { useAppStore } from '../store/useAppStore';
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
});

function computeMetric(widget: DashboardWidget, workers: WorkerRecord[]): number {
  if (widget.metric === 'count') return workers.length;
  if (widget.metric === 'vacantes') return workers.filter((w) => !w.plazaOcupada).length;
  if (widget.metric === 'pluriempleo') return workers.filter((w) => w.vinculo === 'Pluriempleo').length;
  if (widget.metric === 'mision') return workers.filter((w) => w.enMision || w.vinculo === 'Misión').length;

  const getVal = (w: WorkerRecord) =>
    widget.columnKey === 'total_calculado'
      ? w.calculatedTotalCents
      : typeof w.fields[widget.columnKey] === 'number'
        ? (w.fields[widget.columnKey] as number)
        : 0;

  if (widget.metric === 'sum') return workers.reduce((acc, w) => acc + getVal(w), 0);
  if (widget.metric === 'avg') {
    return workers.length === 0 ? 0 : Math.round(workers.reduce((acc, w) => acc + getVal(w), 0) / workers.length);
  }
  return 0;
}

export function DashboardPage({ effectiveMode }: { effectiveMode: 'light' | 'dark' }) {
  const styles = useStyles();
  const {
    sessionUser,
    dashboardMonthId,
    setDashboardMonthId,
    setActiveMonthId,
    setActiveRoute,
    setPlantillaQuickFilter,
  } = useAppStore();
  const isAdmin = sessionUser?.role === 'admin';

  const { data: months = [] } = useMonthsQuery();
  const selectedMonthId = dashboardMonthId || months[0]?.monthId || '';
  const { data: workers = [] } = useWorkersQuery(selectedMonthId);
  const { data: widgets = [] } = useDashboardWidgetsQuery();
  const saveDashboard = useSaveDashboardMutation();

  const [editorOpen, setEditorOpen] = useState(false);
  const [draftTitle, setDraftTitle] = useState('');
  const [draftKind, setDraftKind] = useState<'kpi' | 'chart'>('kpi');
  const [draftMetric, setDraftMetric] = useState<DashboardWidget['metric']>('sum');
  const [draftGroupBy, setDraftGroupBy] = useState<NonNullable<DashboardWidget['groupBy']>>('estamento');
  const [draftChartType, setDraftChartType] = useState<NonNullable<DashboardWidget['chartType']>>('bar');

  const kpis = useMemo(() => widgets.filter((w) => w.kind === 'kpi'), [widgets]);
  const charts = useMemo(() => widgets.filter((w) => w.kind === 'chart'), [widgets]);

  const activeMonthObj = months.find((m) => m.monthId === selectedMonthId);
  const textColor = effectiveMode === 'dark' ? '#e2e8f0' : '#1e293b';
  const mutedColor = effectiveMode === 'dark' ? '#94a3b8' : '#64748b';
  const gridLineColor = effectiveMode === 'dark' ? 'rgba(148,163,184,0.16)' : 'rgba(15,23,42,0.08)';

  const handleKpiClick = (kpi: DashboardWidget) => {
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

  const buildChartOption = (w: DashboardWidget) => {
    const groupKey = w.groupBy ?? 'estamento';
    const buckets = new Map<string, WorkerRecord[]>();
    for (const worker of workers) {
      const k = String(worker[groupKey] || 'Sin clasificar');
      const arr = buckets.get(k) ?? [];
      arr.push(worker);
      buckets.set(k, arr);
    }
    const labels = Array.from(buckets.keys());
    const isMoney = w.metric === 'sum' || w.metric === 'avg';
    const values = labels.map((l) => {
      const items = buckets.get(l) ?? [];
      const raw = computeMetric(w, items);
      return isMoney ? Number((raw / 100).toFixed(2)) : raw;
    });

    if (w.chartType === 'pie') {
      return {
        tooltip: { trigger: 'item' },
        legend: { bottom: 0, textStyle: { color: mutedColor, fontSize: 11 } },
        series: [
          {
            type: 'pie',
            radius: ['42%', '70%'],
            center: ['50%', '43%'],
            itemStyle: { borderRadius: 4, borderWidth: 1, borderColor: effectiveMode === 'dark' ? '#1e293b' : '#ffffff' },
            label: { color: textColor, fontSize: 11 },
            data: labels.map((name, i) => ({ name, value: values[i] })),
          },
        ],
      };
    }

    return {
      tooltip: {
        trigger: 'axis',
        valueFormatter: (val: unknown) =>
          isMoney ? formatCubanCents(Math.round(Number(val) * 100), true) : formatIntegerLocale(Number(val)),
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
          itemStyle: { color: '#0e7490', borderRadius: w.chartType === 'line' ? 0 : [4, 4, 0, 0] },
          lineStyle: { width: 2.5, color: '#0e7490' },
          areaStyle: w.chartType === 'line' ? { color: 'rgba(14,116,144,0.16)' } : undefined,
        },
      ],
    };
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
    await saveDashboard.mutateAsync(next);
    setDraftTitle('');
  };

  const moveWidget = async (idx: number, dir: -1 | 1) => {
    const next = [...widgets];
    const target = idx + dir;
    if (target < 0 || target >= next.length) return;
    [next[idx], next[target]] = [next[target], next[idx]];
    await saveDashboard.mutateAsync(next);
  };

  const removeWidget = async (id: string) => {
    await saveDashboard.mutateAsync(widgets.filter((w) => w.id !== id));
  };

  return (
    <div className={styles.page}>
      <div className={styles.header}>
        <div>
          <Text size={600} weight="semibold" style={{ display: 'block' }}>
            Dashboard
          </Text>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
            Resumen ejecutivo independiente · {activeMonthObj?.label ?? 'Sin mes'}{' '}
            {activeMonthObj?.closed ? '· Cerrado' : '· Abierto'}
          </Text>
        </div>

        <div style={{ display: 'flex', alignItems: 'center', gap: '8px', flexWrap: 'wrap' }}>
          <Dropdown
            size="small"
            aria-label="Mes del dashboard"
            value={activeMonthObj?.label ?? 'Seleccionar mes'}
            selectedOptions={[selectedMonthId]}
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

      {/* Tarjetas KPI (clicable para filtrar Plantilla) */}
      <div className={styles.kpiGrid}>
        {kpis.map((kpi) => {
          const val = computeMetric(kpi, workers);
          const isMoney = kpi.metric === 'sum' || kpi.metric === 'avg';
          return (
            <Card
              key={kpi.id}
              className={styles.kpiCard}
              onClick={() => handleKpiClick(kpi)}
              role="button"
              tabIndex={0}
              onKeyDown={(e) => e.key === 'Enter' && handleKpiClick(kpi)}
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

      {/* Gráficos ECharts visualmente diferenciados de las tarjetas KPI */}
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

      {/* Modal de configuración de Dashboard (solo Admin) */}
      <Dialog open={editorOpen} onOpenChange={(_, d) => !d.open && setEditorOpen(false)}>
        <DialogSurface style={{ maxWidth: '640px', width: '92vw' }}>
          <DialogBody>
            <DialogTitle>Configurar Dashboard</DialogTitle>
            <DialogContent style={{ display: 'flex', flexDirection: 'column', gap: '12px' }}>
              <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                Añada, reordene o elimine tarjetas KPI y gráficos. Los cambios se guardan en la configuración persistente.
              </Text>

              <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(150px, 1fr))', gap: '8px', alignItems: 'end' }}>
                <Field label="Título">
                  <Input value={draftTitle} onChange={(_, d) => setDraftTitle(d.value)} placeholder="Ej. Antigüedad total" />
                </Field>
                <Field label="Tipo">
                  <Dropdown
                    value={draftKind === 'kpi' ? 'Tarjeta KPI' : 'Gráfico ECharts'}
                    selectedOptions={[draftKind]}
                    onOptionSelect={(_, d) => d.optionValue && setDraftKind(d.optionValue as 'kpi' | 'chart')}
                  >
                    <Option value="kpi">Tarjeta KPI</Option>
                    <Option value="chart">Gráfico ECharts</Option>
                  </Dropdown>
                </Field>
                <Field label="Métrica">
                  <Dropdown
                    value={draftMetric}
                    selectedOptions={[draftMetric]}
                    onOptionSelect={(_, d) => d.optionValue && setDraftMetric(d.optionValue as DashboardWidget['metric'])}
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
                        onOptionSelect={(_, d) => d.optionValue && setDraftGroupBy(d.optionValue as NonNullable<DashboardWidget['groupBy']>)}
                      >
                        <Option value="estamento">Estamento</Option>
                        <Option value="categoria">Categoría</Option>
                        <Option value="grupo">Grupo</Option>
                        <Option value="vinculo">Vínculo</Option>
                      </Dropdown>
                    </Field>
                    <Field label="Gráfico">
                      <Dropdown
                        value={draftChartType}
                        selectedOptions={[draftChartType]}
                        onOptionSelect={(_, d) => d.optionValue && setDraftChartType(d.optionValue as NonNullable<DashboardWidget['chartType']>)}
                      >
                        <Option value="bar">Barras</Option>
                        <Option value="line">Líneas</Option>
                        <Option value="pie">Pastel</Option>
                      </Dropdown>
                    </Field>
                  </>
                )}
              </div>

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

              <div style={{ display: 'flex', flexDirection: 'column', gap: '6px', maxHeight: '280px', overflowY: 'auto' }}>
                {widgets.map((w, idx) => (
                  <div key={w.id} className={styles.widgetRow}>
                    <div>
                      <Text weight="semibold" size={300}>
                        {w.title}
                      </Text>
                      <Text size={100} style={{ display: 'block', color: tokens.colorNeutralForeground3 }}>
                        {w.kind.toUpperCase()} · {w.metric}
                        {w.groupBy ? ` · por ${w.groupBy}` : ''}
                      </Text>
                    </div>
                    <div style={{ display: 'flex', gap: '4px' }}>
                      <Button size="small" appearance="subtle" icon={<ArrowUpRegular />} onClick={() => moveWidget(idx, -1)} aria-label="Subir" />
                      <Button size="small" appearance="subtle" icon={<ArrowDownRegular />} onClick={() => moveWidget(idx, 1)} aria-label="Bajar" />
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
