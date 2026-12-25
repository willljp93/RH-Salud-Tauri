import { useEffect, useMemo, useState } from 'react';
import { useForm, Controller } from 'react-hook-form';
import { zodResolver } from '@hookform/resolvers/zod';
import { z } from 'zod';
import {
  Button,
  Combobox,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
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
import { AddRegular, SaveRegular } from '@fluentui/react-icons';
import type { CatalogItem, SalaryScale, SchemaColumn, WorkerRecord } from '../api/types';
import { formatCubanCents, isValidCi11, normalizeCi11, parseCubanMoneyToCents } from '../utils/format';

const useStyles = makeStyles({
  gridIdentity: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fit, minmax(125px, 1fr))',
    gap: '10px',
    marginBottom: '14px',
  },
  gridWide: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fit, minmax(230px, 1fr))',
    gap: '10px',
    marginBottom: '14px',
  },
  gridMoney: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fit, minmax(155px, 1fr))',
    gap: '10px',
    marginBottom: '14px',
  },
  totalStrip: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    padding: '10px 14px',
    borderRadius: '6px',
    backgroundColor: tokens.colorSubtleBackgroundSelected,
    border: `1px solid ${tokens.colorBrandStroke2}`,
    marginTop: '8px',
  },
});

const workerSchema = z.object({
  nombre: z.string().trim().min(3, 'Ingrese nombre y apellidos.'),
  ci: z
    .string()
    .refine((v) => isValidCi11(v), 'El CI debe contener exactamente 11 dígitos.'),
  plaza: z.string().trim().min(1, 'Indique la plaza (ej. Plantilla o Pluriempleo).'),
  categoria: z.string().min(1, 'Seleccione categoría.'),
  grupo: z.string().min(1, 'Seleccione grupo.'),
  estamento: z.string().min(1, 'Seleccione estamento.'),
  vinculo: z.enum(['Plantilla', 'Pluriempleo', 'Contrato Determinado', 'Misión']),
  cargo: z.string().min(2, 'Seleccione o escriba cargo.'),
  plazaOcupada: z.boolean(),
  enMision: z.boolean(),
});

type WorkerFormValues = z.infer<typeof workerSchema>;

interface WorkerModalProps {
  open: boolean;
  monthId: string;
  initialWorker: WorkerRecord | null;
  existingWorkers: WorkerRecord[];
  schema: SchemaColumn[];
  catalogs: CatalogItem[];
  scales: SalaryScale[];
  isAdmin: boolean;
  onCreateCatalogOption: (catalogKey: CatalogItem['catalogKey'], label: string) => Promise<void>;
  onClose: () => void;
  onSave: (worker: WorkerRecord) => Promise<void>;
}

export function WorkerModal({
  open,
  monthId,
  initialWorker,
  existingWorkers,
  schema,
  catalogs,
  scales,
  isAdmin,
  onCreateCatalogOption,
  onClose,
  onSave,
}: WorkerModalProps) {
  const styles = useStyles();
  const [moneyInputs, setMoneyInputs] = useState<Record<string, string>>({});
  const [moneyErrors, setMoneyErrors] = useState<Record<string, string>>({});
  const [formError, setFormError] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);

  const moneyColumns = useMemo(
    () =>
      schema
        .filter((c) => c.fieldType === 'money')
        .sort((a, b) => a.sortOrder - b.sortOrder),
    [schema]
  );

  const {
    control,
    handleSubmit,
    reset,
    watch,
    setValue,
    formState: { errors },
  } = useForm<WorkerFormValues>({
    resolver: zodResolver(workerSchema),
    defaultValues: {
      nombre: '',
      ci: '',
      plaza: 'Plantilla',
      categoria: '',
      grupo: '',
      estamento: '',
      vinculo: 'Plantilla',
      cargo: '',
      plazaOcupada: true,
      enMision: false,
    },
  });

  useEffect(() => {
    if (!open) return;
    setFormError(null);
    setMoneyErrors({});
    if (initialWorker) {
      reset({
        nombre: initialWorker.nombre,
        ci: initialWorker.ci,
        plaza: initialWorker.plaza || (initialWorker.vinculo === 'Pluriempleo' ? 'Pluriempleo' : 'Plantilla'),
        categoria: initialWorker.categoria,
        grupo: initialWorker.grupo,
        estamento: initialWorker.estamento,
        vinculo: initialWorker.vinculo,
        cargo: initialWorker.cargo,
        plazaOcupada: initialWorker.plazaOcupada,
        enMision: initialWorker.enMision,
      });
      const initialMoney: Record<string, string> = {};
      for (const col of moneyColumns) {
        const cents =
          typeof initialWorker.fields[col.key] === 'number'
            ? (initialWorker.fields[col.key] as number)
            : 0;
        initialMoney[col.key] = cents === 0 ? '' : formatCubanCents(cents);
      }
      setMoneyInputs(initialMoney);
    } else {
      reset({
        nombre: '',
        ci: '',
        plaza: 'Plantilla',
        categoria: '',
        grupo: '',
        estamento: '',
        vinculo: 'Plantilla',
        cargo: '',
        plazaOcupada: true,
        enMision: false,
      });
      setMoneyInputs({});
    }
  }, [open, initialWorker, moneyColumns, reset]);

  const liveTotalCents = useMemo(() => {
    let sum = 0;
    for (const col of moneyColumns) {
      if (!col.sumsToTotal) continue;
      const raw = (moneyInputs[col.key] ?? '').trim();
      if (!raw) continue;
      const parsed = parseCubanMoneyToCents(raw);
      if (parsed.ok) sum += parsed.cents;
    }
    return sum;
  }, [moneyInputs, moneyColumns]);

  const selectedGrupo = watch('grupo');
  useEffect(() => {
    if (!open || !selectedGrupo) return;
    const scale = scales.find((s) => s.grupo === selectedGrupo);
    if (scale && !moneyInputs.sal_escala) {
      setMoneyInputs((prev) => ({
        ...prev,
        sal_escala: formatCubanCents(scale.salarioEscalaCents),
      }));
    }
  }, [selectedGrupo, scales, open, moneyInputs.sal_escala]);

  const estamentoOpts = catalogs.filter((c) => c.catalogKey === 'estamentos' && c.active);
  const categoriaOpts = catalogs.filter((c) => c.catalogKey === 'categorias' && c.active);
  const cargoOpts = catalogs.filter((c) => c.catalogKey === 'cargos' && c.active);

  const onSubmit = async (vals: WorkerFormValues) => {
    setFormError(null);
    const cleanCi = normalizeCi11(vals.ci);
    const cleanPlaza = vals.plaza.trim();

    // Pluriempleo: el mismo CI puede existir en plazas distintas, pero nunca duplicado en la misma plaza.
    const dup = existingWorkers.find(
      (w) =>
        w.ci === cleanCi &&
        (w.plaza || 'Plantilla').trim().toLowerCase() === cleanPlaza.toLowerCase() &&
        w.id !== initialWorker?.id
    );
    if (dup) {
      setFormError(
        `Ya existe el CI ${cleanCi} en la plaza "${cleanPlaza}" (${dup.nombre}). Para pluriempleo cambie el nombre de plaza (ej. "Pluriempleo Guardia").`
      );
      return;
    }

    const nextFields: Record<string, number | string | boolean | null> = {
      ...(initialWorker?.fields ?? {}),
    };
    const nextMoneyErrors: Record<string, string> = {};

    for (const col of moneyColumns) {
      const raw = (moneyInputs[col.key] ?? '').trim();
      if (!raw) {
        nextFields[col.key] = 0;
        continue;
      }
      const parsed = parseCubanMoneyToCents(raw);
      if (parsed.ok === false) {
        nextMoneyErrors[col.key] = parsed.error;
      } else {
        nextFields[col.key] = parsed.cents;
      }
    }

    if (Object.keys(nextMoneyErrors).length > 0) {
      setMoneyErrors(nextMoneyErrors);
      setFormError(
        'Corrija los importes inválidos antes de guardar (formato cubano: ej. 4.500 o 4.500,50).'
      );
      return;
    }

    setSaving(true);
    try {
      await onSave({
        id: initialWorker?.id ?? '',
        monthId,
        rowOrder: initialWorker?.rowOrder ?? existingWorkers.length + 1,
        nombre: vals.nombre.trim(),
        ci: cleanCi,
        plaza: cleanPlaza,
        categoria: vals.categoria,
        grupo: vals.grupo,
        estamento: vals.estamento,
        vinculo: vals.vinculo,
        cargo: vals.cargo,
        plazaOcupada: vals.plazaOcupada,
        enMision: vals.enMision || vals.vinculo === 'Misión',
        excelTotalCents: initialWorker?.excelTotalCents ?? null,
        fields: nextFields,
        calculatedTotalCents: liveTotalCents,
        updatedAt: new Date().toISOString(),
      });
      onClose();
    } catch (err) {
      setFormError(err instanceof Error ? err.message : 'No se pudo guardar el registro.');
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog open={open} onOpenChange={(_, d) => !d.open && onClose()}>
      <DialogSurface style={{ maxWidth: '820px', width: '94vw' }}>
        <form onSubmit={handleSubmit(onSubmit)}>
          <DialogBody>
            <DialogTitle>{initialWorker ? 'Editar trabajador' : 'Nuevo trabajador'}</DialogTitle>
            <DialogContent style={{ overflowX: 'hidden', maxHeight: '72vh' }}>
              {formError && (
                <MessageBar intent="error" style={{ marginBottom: '12px' }}>
                  <MessageBarBody>{formError}</MessageBarBody>
                </MessageBar>
              )}

              <div className={styles.gridWide}>
                <Controller
                  name="nombre"
                  control={control}
                  render={({ field }) => (
                    <Field label="Nombre y apellidos *" validationMessage={errors.nombre?.message}>
                      <Input {...field} placeholder="Nombre completo" />
                    </Field>
                  )}
                />
                <Controller
                  name="cargo"
                  control={control}
                  render={({ field }) => (
                    <Field label="Cargo actual *" validationMessage={errors.cargo?.message}>
                      <Combobox
                        freeform
                        value={field.value}
                        onOptionSelect={(_, d) => d.optionValue && field.onChange(d.optionValue)}
                        onInput={(e) => field.onChange((e.target as HTMLInputElement).value)}
                        placeholder="Buscar o crear cargo"
                      >
                        {cargoOpts.map((opt) => (
                          <Option key={opt.id} value={opt.label}>
                            {opt.label}
                          </Option>
                        ))}
                      </Combobox>
                      {isAdmin &&
                        field.value.trim().length > 2 &&
                        !cargoOpts.some((c) => c.label === field.value.trim()) && (
                          <Button
                            size="small"
                            appearance="subtle"
                            icon={<AddRegular />}
                            onClick={() => onCreateCatalogOption('cargos', field.value.trim())}
                            style={{ marginTop: '4px', width: 'fit-content' }}
                          >
                            Agregar "{field.value.trim()}" al catálogo
                          </Button>
                        )}
                    </Field>
                  )}
                />
              </div>

              <div className={styles.gridIdentity}>
                <Controller
                  name="ci"
                  control={control}
                  render={({ field }) => (
                    <Field label="CI (11 dígitos) *" validationMessage={errors.ci?.message}>
                      <Input
                        {...field}
                        maxLength={11}
                        placeholder="00120545678"
                        className="mono-num"
                      />
                    </Field>
                  )}
                />
                <Controller
                  name="plaza"
                  control={control}
                  render={({ field }) => (
                    <Field label="Plaza / Contrato *" validationMessage={errors.plaza?.message}>
                      <Input
                        {...field}
                        placeholder="Plantilla o Pluriempleo"
                      />
                    </Field>
                  )}
                />
                <Controller
                  name="categoria"
                  control={control}
                  render={({ field }) => (
                    <Field label="Categoría *" validationMessage={errors.categoria?.message}>
                      <Combobox
                        value={field.value}
                        onOptionSelect={(_, d) => d.optionValue && field.onChange(d.optionValue)}
                        placeholder="C / T / S / O / A"
                      >
                        {categoriaOpts.map((c) => (
                          <Option key={c.id} value={c.code}>
                            {c.label}
                          </Option>
                        ))}
                      </Combobox>
                    </Field>
                  )}
                />
                <Controller
                  name="grupo"
                  control={control}
                  render={({ field }) => (
                    <Field label="Grupo (Escala) *" validationMessage={errors.grupo?.message}>
                      <Combobox
                        value={field.value}
                        onOptionSelect={(_, d) => {
                          if (!d.optionValue) return;
                          field.onChange(d.optionValue);
                          const sc = scales.find((s) => s.grupo === d.optionValue);
                          if (sc) {
                            setMoneyInputs((prev) => ({
                              ...prev,
                              sal_escala: formatCubanCents(sc.salarioEscalaCents),
                            }));
                          }
                        }}
                        placeholder="IV–XXV"
                      >
                        {scales.map((s) => (
                          <Option key={s.grupo} value={s.grupo} text={s.grupo}>
                            {s.grupo} · {formatCubanCents(s.salarioEscalaCents, true)}
                          </Option>
                        ))}
                      </Combobox>
                    </Field>
                  )}
                />
                <Controller
                  name="estamento"
                  control={control}
                  render={({ field }) => (
                    <Field label="Estamento *" validationMessage={errors.estamento?.message}>
                      <Combobox
                        value={field.value}
                        onOptionSelect={(_, d) => d.optionValue && field.onChange(d.optionValue)}
                        placeholder="Seleccionar"
                      >
                        {estamentoOpts.map((e) => (
                          <Option key={e.id} value={e.label}>
                            {e.label}
                          </Option>
                        ))}
                      </Combobox>
                    </Field>
                  )}
                />
                <Controller
                  name="vinculo"
                  control={control}
                  render={({ field }) => (
                    <Field label="Vínculo *">
                      <Combobox
                        value={field.value}
                        onOptionSelect={(_, d) => {
                          if (d.optionValue) {
                            field.onChange(d.optionValue);
                            if (d.optionValue === 'Misión') setValue('enMision', true);
                            if (d.optionValue === 'Pluriempleo' && watch('plaza') === 'Plantilla') {
                              setValue('plaza', 'Pluriempleo');
                            } else if (
                              d.optionValue === 'Plantilla' &&
                              watch('plaza') === 'Pluriempleo'
                            ) {
                              setValue('plaza', 'Plantilla');
                            }
                          }
                        }}
                      >
                        <Option value="Plantilla">Plantilla</Option>
                        <Option value="Pluriempleo">Pluriempleo</Option>
                        <Option value="Contrato Determinado">Contrato Determinado</Option>
                        <Option value="Misión">Misión</Option>
                      </Combobox>
                    </Field>
                  )}
                />
              </div>

              <div style={{ display: 'flex', gap: '20px', marginBottom: '12px', flexWrap: 'wrap' }}>
                <Controller
                  name="plazaOcupada"
                  control={control}
                  render={({ field }) => (
                    <Switch
                      checked={field.value}
                      onChange={(_, d) => field.onChange(d.checked)}
                      label="Plaza cubierta"
                    />
                  )}
                />
                <Controller
                  name="enMision"
                  control={control}
                  render={({ field }) => (
                    <Switch
                      checked={field.value}
                      onChange={(_, d) => field.onChange(d.checked)}
                      label="En misión"
                    />
                  )}
                />
              </div>

              <Text size={300} weight="semibold" style={{ display: 'block', marginBottom: '8px' }}>
                Conceptos salariales (CUP · formato cubano: 4.500 = cuatro mil quinientos)
              </Text>
              <div className={styles.gridMoney}>
                {moneyColumns.map((col) => (
                  <Field
                    key={col.key}
                    label={`${col.label}${!col.visible ? ' (oculta)' : ''}`}
                    validationMessage={moneyErrors[col.key]}
                  >
                    <Input
                      value={moneyInputs[col.key] ?? ''}
                      onChange={(_, d) => {
                        setMoneyInputs((prev) => ({ ...prev, [col.key]: d.value }));
                        setMoneyErrors((prev) => {
                          const next = { ...prev };
                          delete next[col.key];
                          return next;
                        });
                      }}
                      placeholder="0,00"
                      className="mono-num"
                      contentAfter={
                        <span style={{ fontSize: '11px', color: tokens.colorNeutralForeground3 }}>
                          CUP
                        </span>
                      }
                    />
                  </Field>
                ))}
              </div>

              <div className={styles.totalStrip}>
                <Text size={300} weight="semibold">
                  Total calculado en vivo (incluye columnas ocultas que suman)
                </Text>
                <Text
                  size={500}
                  weight="semibold"
                  className="mono-num"
                  style={{ color: tokens.colorBrandForeground1 }}
                >
                  {formatCubanCents(liveTotalCents, true)}
                </Text>
              </div>
            </DialogContent>
            <DialogActions>
              <Button appearance="secondary" onClick={onClose} disabled={saving}>
                Cancelar
              </Button>
              <Button type="submit" appearance="primary" icon={<SaveRegular />} disabled={saving}>
                {saving ? 'Guardando…' : 'Guardar trabajador'}
              </Button>
            </DialogActions>
          </DialogBody>
        </form>
      </DialogSurface>
    </Dialog>
  );
}
