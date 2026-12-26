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
import { formatPeriodLabel } from '../utils/format';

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
  emptyCard: {
    padding: '28px',
    borderRadius: '8px',
    border: `1px dashed ${tokens.colorNeutralStroke1}`,
    textAlign: 'center',
  },
});

function nextPeriod(basePeriod?: string): string {
  const now = new Date();
  if (!basePeriod || !/^\d{4}-\d{2}$/.test(basePeriod)) {
    return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, '0')}`;
  }
  const [yStr, mStr] = basePeriod.split('-');
  let y = Number(yStr);
  let m = Number(mStr) + 1;
  if (m > 12) {
    m = 1;
    y += 1;
  }
  return `${y}-${String(m).padStart(2, '0')}`;
}

export function MesesPage() {
  const styles = useStyles();
  const qc = useQueryClient();
  const { sessionUser, activeMonthId, setActiveMonthId, pushBanner } = useAppStore();
  const isAdmin = sessionUser?.role === 'admin';
  const { data: months = [] } = useMonthsQuery();

  const [createOpen, setCreateOpen] = useState(false);
  const [copySource, setCopySource] = useState<MonthRecord | null>(null);
  const [deleteTarget, setDeleteTarget] = useState<MonthRecord | null>(null);
  const [deleteConfirmText, setDeleteConfirmText] = useState('');
  const [period, setPeriod] = useState(() => nextPeriod());
  const [label, setLabel] = useState(() => formatPeriodLabel(nextPeriod()));

  const refresh = () => {
    qc.invalidateQueries({ queryKey: qk.months });
    qc.invalidateQueries({ queryKey: ['workers'] });
    qc.invalidateQueries({ queryKey: ['dashboard-summary'] });
    qc.invalidateQueries({ queryKey: ['compare'] });
    qc.invalidateQueries({ queryKey: qk.backups });
  };

  return (
    <div className={styles.page}>
      <div className={styles.header}>
        <div>
          <Text size={600} weight="semibold" style={{ display: 'block' }}>
            Meses
          </Text>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
            Ciclo mensual independiente por month_id · crear vacío, copiar transaccional, cerrar o reabrir con auditoría
          </Text>
        </div>

        {isAdmin && (
          <Button
            appearance="primary"
            size="small"
            icon={<AddRegular />}
            onClick={() => {
              const p = nextPeriod(months[0]?.period);
              setPeriod(p);
              setLabel(formatPeriodLabel(p));
              setCreateOpen(true);
            }}
          >
            Crear mes vacío
          </Button>
        )}
      </div>

      {months.length === 0 ? (
        <div className={styles.emptyCard}>
          <Text size={400} weight="semibold" style={{ display: 'block' }}>
            No hay meses creados todavía
          </Text>
          <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
            {isAdmin
              ? 'Cree un mes vacío con el botón superior o use el Asistente Excel desde Administración.'
              : 'Solicite a un administrador crear o importar un mes para consultar la nómina.'}
          </Text>
        </div>
      ) : (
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
                          const p = nextPeriod(m.period);
                          setCopySource(m);
                          setPeriod(p);
                          setLabel(formatPeriodLabel(p));
                        }}
                      >
                        Copiar a nuevo mes
                      </Button>
                      <Button
                        size="small"
                        appearance="subtle"
                        icon={m.closed ? <LockOpenRegular /> : <LockClosedRegular />}
                        onClick={async () => {
                          try {
                            await dataAdapter.setMonthClosed(m.monthId, !m.closed);
                            refresh();
                            pushBanner({
                              intent: 'info',
                              title: m.closed ? 'Mes reabierto (auditado)' : 'Mes cerrado (solo lectura)',
                              body: `${m.label} quedó ${m.closed ? 'abierto para edición' : 'bloqueado contra cambios'}.`,
                            });
                          } catch (err) {
                            pushBanner({
                              intent: 'error',
                              title: 'No se pudo cambiar estado del mes',
                              body: err instanceof Error ? err.message : 'Error de estado mensual.',
                            });
                          }
                        }}
                      >
                        {m.closed ? 'Reabrir' : 'Cerrar'}
                      </Button>
                      <Button
                        size="small"
                        appearance="subtle"
                        disabled={m.closed}
                        title={m.closed ? 'Reabra el mes antes de eliminarlo' : 'Eliminar mes'}
                        icon={<DeleteRegular style={{ color: tokens.colorPaletteRedForeground1 }} />}
                        onClick={() => {
                          setDeleteConfirmText('');
                          setDeleteTarget(m);
                        }}
                        aria-label="Eliminar mes"
                      />
                    </>
                  )}
                </div>
              </Card>
            );
          })}
        </div>
      )}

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
                <Input
                  value={period}
                  onChange={(_, d) => {
                    setPeriod(d.value);
                    if (/^\d{4}-\d{2}$/.test(d.value)) {
                      setLabel(formatPeriodLabel(d.value));
                    }
                  }}
                  placeholder="2025-04"
                  className="mono-num"
                />
              </Field>
              <Field label="Etiqueta visible">
                <Input value={label} onChange={(_, d) => setLabel(d.value)} placeholder="Abril 2025" />
              </Field>
            </DialogContent>
            <DialogActions>
              <Button
                appearance="secondary"
                onClick={() => {
                  setCreateOpen(false);
                  setCopySource(null);
                }}
              >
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

      <Dialog
        open={Boolean(deleteTarget)}
        onOpenChange={(_, d) => {
          if (!d.open) {
            setDeleteTarget(null);
            setDeleteConfirmText('');
          }
        }}
      >
        <DialogSurface style={{ maxWidth: '440px' }}>
          <DialogBody>
            <DialogTitle>Eliminar mes {deleteTarget?.label}</DialogTitle>
            <DialogContent style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>
              <Text size={200}>
                Se creará y verificará un respaldo SQLite completo antes de eliminar todos los registros de {deleteTarget?.period}.
              </Text>
              {deleteTarget?.closed ? (
                <Text size={200} style={{ color: tokens.colorPaletteRedForeground1 }}>
                  Este mes está cerrado. Debe reabrirlo antes de poder eliminarlo.
                </Text>
              ) : (
                <Field label='Escriba exactamente "ELIMINAR MES" para confirmar'>
                  <Input
                    className="mono-num"
                    value={deleteConfirmText}
                    onChange={(_, d) => setDeleteConfirmText(d.value)}
                    placeholder="ELIMINAR MES"
                  />
                </Field>
              )}
            </DialogContent>
            <DialogActions>
              <Button
                appearance="secondary"
                onClick={() => {
                  setDeleteTarget(null);
                  setDeleteConfirmText('');
                }}
              >
                Cancelar
              </Button>
              <Button
                appearance="primary"
                disabled={Boolean(deleteTarget?.closed) || deleteConfirmText.trim() !== 'ELIMINAR MES'}
                style={{ backgroundColor: tokens.colorPaletteRedBackground3 }}
                onClick={async () => {
                  if (!deleteTarget) return;
                  try {
                    const backup = await dataAdapter.deleteMonth(
                      deleteTarget.monthId,
                      deleteConfirmText.trim()
                    );
                    refresh();
                    setDeleteTarget(null);
                    setDeleteConfirmText('');
                    pushBanner({
                      intent: 'warning',
                      title: 'Mes eliminado tras respaldo verificado',
                      body: `Respaldo: ${backup.path} (SHA-256: ${backup.sha256.slice(0, 12)}…)`,
                    });
                  } catch (err) {
                    pushBanner({
                      intent: 'error',
                      title: 'No se pudo eliminar el mes',
                      body: err instanceof Error ? err.message : 'Falló la verificación previa o el borrado.',
                    });
                  }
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
