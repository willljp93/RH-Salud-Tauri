import { useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import {
  Button,
  Card,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  Input,
  makeStyles,
  Text,
  tokens,
} from '@fluentui/react-components';
import {
  AddRegular,
  CopyRegular,
  DeleteRegular,
  LockClosedRegular,
  LockOpenRegular,
  StarRegular,
} from '@fluentui/react-icons';
import { dataAdapter } from '../api/adapter';
import { qk, useMonthsQuery } from '../api/hooks';
import type { MonthRecord } from '../api/types';
import { useAppStore } from '../store/useAppStore';

const useStyles = makeStyles({
  page: {
    display: 'flex',
    flexDirection: 'column',
    gap: '14px',
    overflowY: 'auto',
    height: '100%',
  },
  header: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '12px',
    flexWrap: 'wrap',
  },
  grid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fill, minmax(310px, 1fr))',
    gap: '12px',
  },
  card: {
    padding: '16px',
    borderRadius: '8px',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    display: 'flex',
    flexDirection: 'column',
    gap: '10px',
  },
});

export function MesesPage() {
  const styles = useStyles();
  const qc = useQueryClient();
  const { sessionUser, activeMonthId, setActiveMonthId, pushBanner } = useAppStore();
  const isAdmin = sessionUser?.role === 'admin';
  const { data: months = [] } = useMonthsQuery();

  const [createOpen, setCreateOpen] = useState(false);
  const [copySource, setCopySource] = useState<MonthRecord | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<MonthRecord | null>(null);
  const [period, setPeriod] = useState('2025-04');
  const [label, setLabel] = useState('Abril 2025');

  const refresh = () => {
    qc.invalidateQueries({ queryKey: qk.months });
    qc.invalidateQueries({ queryKey: ['workers'] });
    qc.invalidateQueries({ queryKey: ['compare'] });
  };

  return (
    <div className={styles.page}>
      <div className={styles.header}>
        <div>
          <Text size={600} weight="semibold" style={{ display: 'block' }}>
            Meses
          </Text>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
            Ciclo mensual independiente por month_id · crear vacío, copiar transaccional, cerrar o reabrir
          </Text>
        </div>

        {isAdmin && (
          <Button appearance="primary" size="small" icon={<AddRegular />} onClick={() => setCreateOpen(true)}>
            Crear mes vacío
          </Button>
        )}
      </div>

      <div className={styles.grid}>
        {months.map((m) => {
          const isActive = m.monthId === activeMonthId;
          return (
            <Card key={m.monthId} className={styles.card}>
              <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                <div>
                  <Text size={400} weight="semibold">
                    {m.label}
                  </Text>
                  <Text size={200} style={{ display: 'block', color: tokens.colorNeutralForeground3 }}>
                    Periodo {m.period} · {m.closed ? 'Cerrado' : 'Abierto'}
                  </Text>
                </div>
                {isActive && (
                  <Text size={200} weight="semibold" style={{ color: tokens.colorBrandForeground1 }}>
                    Activo
                  </Text>
                )}
              </div>

              <Text size={200} style={{ color: tokens.colorNeutralForeground2 }}>
                {m.sourceNote}
              </Text>

              <div style={{ display: 'flex', gap: '6px', flexWrap: 'wrap', marginTop: '4px' }}>
                <Button
                  size="small"
                  appearance={isActive ? 'secondary' : 'outline'}
                  icon={<StarRegular />}
                  onClick={() => setActiveMonthId(m.monthId)}
                >
                  {isActive ? 'En uso' : 'Activar'}
                </Button>
                {isAdmin && (
                  <>
                    <Button
                      size="small"
                      appearance="outline"
                      icon={<CopyRegular />}
                      onClick={() => {
                        setCopySource(m);
                        setPeriod('2025-05');
                        setLabel('Mayo 2025');
                      }}
                    >
                      Copiar a nuevo mes
                    </Button>
                    <Button
                      size="small"
                      appearance="subtle"
                      icon={m.closed ? <LockOpenRegular /> : <LockClosedRegular />}
                      onClick={async () => {
                        await dataAdapter.toggleMonthClosed(m.monthId);
                        refresh();
                      }}
                    >
                      {m.closed ? 'Reabrir' : 'Cerrar'}
                    </Button>
                    <Button
                      size="small"
                      appearance="subtle"
                      icon={<DeleteRegular style={{ color: tokens.colorPaletteRedForeground1 }} />}
                      onClick={() => setDeleteTarget(m)}
                      aria-label="Eliminar mes"
                    />
                  </>
                )}
              </div>
            </Card>
          );
        })}
      </div>

      {/* Modal crear vacío o copiar */}
      <Dialog
        open={createOpen || Boolean(copySource)}
        onOpenChange={(_, d) => {
          if (!d.open) {
            setCreateOpen(false);
            setCopySource(null);
          }
        }}
      >
        <DialogSurface style={{ maxWidth: '420px' }}>
          <DialogBody>
            <DialogTitle>
              {copySource ? `Copiar ${copySource.label} a nuevo mes` : 'Crear mes vacío'}
            </DialogTitle>
            <DialogContent style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>
              <Field label="Periodo (YYYY-MM)">
                <Input value={period} onChange={(_, d) => setPeriod(d.value)} placeholder="2025-04" className="mono-num" />
              </Field>
              <Field label="Etiqueta visible">
                <Input value={label} onChange={(_, d) => setLabel(d.value)} placeholder="Abril 2025" />
              </Field>
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={() => { setCreateOpen(false); setCopySource(null); }}>
                Cancelar
              </Button>
              <Button
                appearance="primary"
                onClick={async () => {
                  try {
                    const created = copySource
                      ? await dataAdapter.copyMonth(copySource.monthId, period, label)
                      : await dataAdapter.createEmptyMonth(period, label);
                    setActiveMonthId(created.monthId);
                    refresh();
                    pushBanner({
                      intent: 'success',
                      title: copySource ? 'Mes copiado correctamente' : 'Mes vacío creado',
                      body: `${created.label} (${created.period}) listo para trabajar.`,
                    });
                    setCreateOpen(false);
                    setCopySource(null);
                  } catch (err) {
                    pushBanner({
                      intent: 'error',
                      title: 'No se pudo completar la operación',
                      body: err instanceof Error ? err.message : 'Error desconocido.',
                    });
                  }
                }}
              >
                {copySource ? 'Copiar mes' : 'Crear mes'}
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>

      <Dialog open={Boolean(deleteTarget)} onOpenChange={(_, d) => !d.open && setDeleteTarget(null)}>
        <DialogSurface style={{ maxWidth: '420px' }}>
          <DialogBody>
            <DialogTitle>Eliminar mes {deleteTarget?.label}</DialogTitle>
            <DialogContent>
              Se creará un respaldo verificado antes de eliminar todos los registros de {deleteTarget?.period}.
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
                  await dataAdapter.deleteMonth(deleteTarget.monthId);
                  refresh();
                  setDeleteTarget(null);
                }}
              >
                Eliminar mes
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </div>
  );
}
