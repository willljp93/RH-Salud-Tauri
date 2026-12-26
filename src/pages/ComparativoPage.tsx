import { useMemo, useState } from 'react';
import {
  Card,
  Dropdown,
  makeStyles,
  MessageBar,
  MessageBarBody,
  Option,
  Tab,
  TabList,
  Text,
  tokens,
} from '@fluentui/react-components';
import { DataTable, type DataColumnDef, type DataTableColumnMeta } from '../components/DataTable/DataTable';
import { useComparisonQuery, useMonthsQuery } from '../api/hooks';
import type { ComparisonEstamentoRow, ComparisonMovement } from '../api/types';
import { formatCubanCents, formatCubanCentsCompact, formatIntegerLocale } from '../utils/format';

const useStyles = makeStyles({
  page: {
    display: 'flex',
    flexDirection: 'column',
    gap: '12px',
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
  kpiStrip: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fit, minmax(200px, 1fr))',
    gap: '10px',
  },
  kpiCard: {
    padding: '12px 14px',
    borderRadius: '8px',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
  },
});

export function ComparativoPage() {
  const styles = useStyles();
  const { data: months = [] } = useMonthsQuery();
  const [baseId, setBaseId] = useState<string>('');
  const [targetId, setTargetId] = useState<string>('');
  const [tab, setTab] = useState<'estamentos' | 'movimientos'>('estamentos');

  const effectiveBase = months.some((m) => m.monthId === baseId)
    ? baseId
    : months[1]?.monthId || months[0]?.monthId || '';
  const effectiveTarget = months.some((m) => m.monthId === targetId)
    ? targetId
    : months[0]?.monthId || '';
  const { data: report, error } = useComparisonQuery(effectiveBase, effectiveTarget);

  const estRows = useMemo(
    () => (report?.estamentos ?? []).map((e) => ({ ...e, id: e.estamento })),
    [report]
  );

  const estCols = useMemo<DataColumnDef<ComparisonEstamentoRow & { id: string }>[]>(
    () => [
      { id: 'estamento', accessorKey: 'estamento', header: 'Área', meta: { label: 'Área', defaultWidth: 190, isName: true } satisfies DataTableColumnMeta },
      { id: 'baseCount', accessorKey: 'baseCount', header: 'Plazas base', meta: { label: 'Plazas base', defaultWidth: 110, align: 'right' } satisfies DataTableColumnMeta },
      { id: 'targetCount', accessorKey: 'targetCount', header: 'Plazas comp.', meta: { label: 'Plazas comp.', defaultWidth: 110, align: 'right' } satisfies DataTableColumnMeta },
      {
        id: 'deltaCount',
        accessorKey: 'deltaCount',
        header: 'Var. plazas',
        meta: { label: 'Var. plazas', defaultWidth: 105, align: 'right' } satisfies DataTableColumnMeta,
        cell: ({ getValue }) => {
          const v = Number(getValue());
          return (
            <span
              className="tabular-nums"
              style={{
                color:
                  v > 0
                    ? tokens.colorPaletteGreenForeground1
                    : v < 0
                      ? tokens.colorPaletteRedForeground1
                      : undefined,
              }}
            >
              {v > 0 ? `+${v}` : v}
            </span>
          );
        },
      },
      {
        id: 'baseTotal',
        accessorKey: 'baseTotalCents',
        header: 'Nómina base',
        meta: { label: 'Nómina base', defaultWidth: 150, align: 'right' } satisfies DataTableColumnMeta,
        cell: ({ getValue }) => <span className="mono-num">{formatCubanCents(Number(getValue()))}</span>,
      },
      {
        id: 'targetTotal',
        accessorKey: 'targetTotalCents',
        header: 'Nómina comp.',
        meta: { label: 'Nómina comp.', defaultWidth: 150, align: 'right' } satisfies DataTableColumnMeta,
        cell: ({ getValue }) => <span className="mono-num">{formatCubanCents(Number(getValue()))}</span>,
      },
      {
        id: 'deltaTotal',
        accessorKey: 'deltaTotalCents',
        header: 'Diferencia CUP',
        meta: { label: 'Diferencia CUP', defaultWidth: 155, align: 'right' } satisfies DataTableColumnMeta,
        cell: ({ getValue }) => {
          const v = Number(getValue());
          return (
            <strong
              className="mono-num"
              style={{
                color:
                  v > 0
                    ? tokens.colorPaletteGreenForeground1
                    : v < 0
                      ? tokens.colorPaletteRedForeground1
                      : undefined,
              }}
            >
              {v > 0 ? '+' : ''}
              {formatCubanCents(v)}
            </strong>
          );
        },
      },
    ],
    []
  );

  const movCols = useMemo<DataColumnDef<ComparisonMovement>[]>(
    () => [
      {
        id: 'kind',
        accessorKey: 'kind',
        header: 'Movimiento',
        meta: { label: 'Movimiento', defaultWidth: 105, align: 'center' } satisfies DataTableColumnMeta,
        cell: ({ getValue }) => {
          const k = String(getValue());
          const label = k === 'alta' ? 'Alta' : k === 'baja' ? 'Baja' : 'Cambio';
          const color =
            k === 'alta'
              ? tokens.colorPaletteGreenForeground1
              : k === 'baja'
                ? tokens.colorPaletteRedForeground1
                : tokens.colorPaletteMarigoldForeground1;
          return <strong style={{ color }}>{label}</strong>;
        },
      },
      { id: 'nombre', accessorKey: 'nombre', header: 'Trabajador', meta: { label: 'Trabajador', defaultWidth: 205, isName: true } satisfies DataTableColumnMeta },
      { id: 'ci', accessorKey: 'ci', header: 'CI', meta: { label: 'CI', defaultWidth: 122, align: 'center' } satisfies DataTableColumnMeta, cell: ({ getValue }) => <span className="mono-num">{String(getValue())}</span> },
      { id: 'plaza', accessorKey: 'plaza', header: 'Plaza', meta: { label: 'Plaza', defaultWidth: 118 } satisfies DataTableColumnMeta },
      { id: 'estamento', accessorKey: 'estamento', header: 'Área', meta: { label: 'Área', defaultWidth: 145 } satisfies DataTableColumnMeta },
      { id: 'detail', accessorKey: 'detail', header: 'Detalle', meta: { label: 'Detalle', defaultWidth: 220 } satisfies DataTableColumnMeta },
      {
        id: 'deltaCents',
        accessorKey: 'deltaCents',
        header: 'Impacto CUP',
        meta: { label: 'Impacto CUP', defaultWidth: 135, align: 'right' } satisfies DataTableColumnMeta,
        cell: ({ getValue }) => {
          const v = Number(getValue());
          return (
            <strong className="mono-num">
              {v > 0 ? '+' : ''}
              {formatCubanCents(v)}
            </strong>
          );
        },
      },
    ],
    []
  );

  const deltaCount = (report?.targetCount ?? 0) - (report?.baseCount ?? 0);
  const deltaMoney = (report?.targetTotalCents ?? 0) - (report?.baseTotalCents ?? 0);
  const altas = (report?.movements ?? []).filter((m) => m.kind === 'alta').length;
  const bajas = (report?.movements ?? []).filter((m) => m.kind === 'baja').length;
  const cambios = (report?.movements ?? []).filter((m) => m.kind === 'cambio').length;

  return (
    <div className={styles.page}>
      <div className={styles.header}>
        <div>
          <Text size={600} weight="semibold" style={{ display: 'block' }}>
            Comparativo mensual
          </Text>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
            Comparación calculada en Rust/SQLite por Área y plaza (incluye pluriempleo y excluye vacantes sin CI de movimientos)
          </Text>
        </div>

        <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap', alignItems: 'center' }}>
          <Dropdown
            size="small"
            aria-label="Mes base"
            value={`Base: ${months.find((m) => m.monthId === effectiveBase)?.label ?? '—'}`}
            selectedOptions={effectiveBase ? [effectiveBase] : []}
            onOptionSelect={(_, d) => d.optionValue && setBaseId(d.optionValue)}
          >
            {months.map((m) => (
              <Option key={m.monthId} value={m.monthId} text={`${m.label} (${m.period})`}>
                {m.label} ({m.period})
              </Option>
            ))}
          </Dropdown>

          <Dropdown
            size="small"
            aria-label="Mes comparado"
            value={`Comparado: ${months.find((m) => m.monthId === effectiveTarget)?.label ?? '—'}`}
            selectedOptions={effectiveTarget ? [effectiveTarget] : []}
            onOptionSelect={(_, d) => d.optionValue && setTargetId(d.optionValue)}
          >
            {months.map((m) => (
              <Option key={m.monthId} value={m.monthId} text={`${m.label} (${m.period})`}>
                {m.label} ({m.period})
              </Option>
            ))}
          </Dropdown>
        </div>
      </div>

      {error && (
        <MessageBar intent="error">
          <MessageBarBody>{error instanceof Error ? error.message : 'Error comparando meses.'}</MessageBarBody>
        </MessageBar>
      )}

      <div className={styles.kpiStrip}>
        <Card className={styles.kpiCard}>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>Variación de plantilla</Text>
          <Text size={500} weight="semibold" className="tabular-nums">
            {deltaCount > 0 ? `+${deltaCount}` : deltaCount} plazas
          </Text>
          <Text size={100} style={{ color: tokens.colorNeutralForeground3 }}>
            {formatIntegerLocale(report?.baseCount ?? 0)} → {formatIntegerLocale(report?.targetCount ?? 0)}
          </Text>
        </Card>
        <Card className={styles.kpiCard}>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>Diferencia en nómina</Text>
          <Text size={500} weight="semibold" className="tabular-nums">
            {deltaMoney > 0 ? '+' : ''}
            {formatCubanCentsCompact(deltaMoney)}
          </Text>
          <Text size={100} style={{ color: tokens.colorNeutralForeground3 }}>
            Comparado contra mes base
          </Text>
        </Card>
        <Card className={styles.kpiCard}>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>Movimientos detectados</Text>
          <Text size={500} weight="semibold" className="tabular-nums">
            {altas} altas · {bajas} bajas
          </Text>
          <Text size={100} style={{ color: tokens.colorNeutralForeground3 }}>
            {cambios} cambios de salario o cargo
          </Text>
        </Card>
      </div>

      <TabList selectedValue={tab} onTabSelect={(_, d) => setTab(d.value as 'estamentos' | 'movimientos')}>
        <Tab value="estamentos">Resumen por Área</Tab>
        <Tab value="movimientos">Movimientos persona por persona ({report?.movements.length ?? 0})</Tab>
      </TabList>

      {tab === 'estamentos' ? (
        <DataTable
          tableId="comparativo-estamentos"
          rows={estRows}
          columns={estCols}
          getSearchText={(r) => r.estamento}
          searchPlaceholder="Filtrar Área…"
          footerTotalLabel="Diferencia total"
          footerTotalValue={`${deltaMoney > 0 ? '+' : ''}${formatCubanCents(deltaMoney, true)}`}
          emptyTitle={months.length === 0 ? 'No hay meses registrados' : 'Sin datos para comparar'}
          emptyDescription="Cree o importe al menos dos meses distintos para analizar variaciones."
        />
      ) : (
        <DataTable
          tableId="comparativo-movimientos"
          rows={report?.movements ?? []}
          columns={movCols}
          getSearchText={(m) => `${m.nombre} ${m.ci} ${m.plaza} ${m.estamento} ${m.detail} ${m.kind}`}
          searchPlaceholder="Buscar movimiento por trabajador, CI, plaza o tipo…"
          emptyTitle="Sin movimientos entre los meses seleccionados"
          emptyDescription="Los registros coinciden en CI/plaza, cargo y salario calculado."
        />
      )}
    </div>
  );
}
