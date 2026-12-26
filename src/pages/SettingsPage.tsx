import { useEffect, useState } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import {
  Avatar,
  Badge,
  Button,
  Card,
  Divider,
  Dropdown,
  Field,
  Input,
  makeStyles,
  Option,
  Switch,
  Text,
  tokens,
} from '@fluentui/react-components';
import {
  ArrowClockwiseRegular,
  CameraRegular,
  CheckmarkRegular,
  ColorRegular,
  KeyRegular,
  PersonRegular,
  ShieldCheckmarkRegular,
} from '@fluentui/react-icons';
import { AvatarCropModal } from '../components/AvatarCropModal';
import { dataAdapter, IS_TAURI_RUNTIME } from '../api/adapter';
import {
  qk,
  useSaveSystemUiSettingsMutation,
  useSystemUiSettingsQuery,
} from '../api/hooks';
import type { SystemUiSettings } from '../api/types';
import {
  useAppStore,
  type DashboardColorPreset,
} from '../store/useAppStore';
import {
  ACCENT_LABELS,
  resolveAccentSwatch,
  type AccentPreset,
  type ThemeMode,
} from '../theme/fluentTheme';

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
  gridTwo: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fit, minmax(360px, 1fr))',
    gap: '14px',
  },
  card: {
    padding: '16px',
    borderRadius: '8px',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    display: 'flex',
    flexDirection: 'column',
    gap: '12px',
  },
  swatches: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fit, minmax(135px, 1fr))',
    gap: '6px',
  },
  previewShell: {
    padding: '12px',
    borderRadius: '8px',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground2,
    display: 'flex',
    flexDirection: 'column',
    gap: '8px',
  },
  miniRow: {
    display: 'grid',
    gridTemplateColumns: '36px 1fr 78px',
    gap: '8px',
    padding: '5px 8px',
    borderRadius: '4px',
    fontSize: '12px',
    alignItems: 'center',
  },
});

interface SettingsPageProps {
  onOpenPasswordDialog: () => void;
}

const TIMEOUT_OPTIONS = [
  { value: '0', label: 'Manual (no cerrar automáticamente)' },
  { value: '4000', label: '4 segundos' },
  { value: '5000', label: '5 segundos' },
  { value: '8000', label: '8 segundos' },
  { value: '15000', label: '15 segundos' },
];

const DASHBOARD_PALETTE_OPTIONS: Array<{ value: DashboardColorPreset; label: string }> = [
  { value: 'accent', label: 'Seguir color de acento' },
  { value: 'clinical', label: 'Clínico (Verde / Teal)' },
  { value: 'ocean', label: 'Océano Windows' },
  { value: 'contrast', label: 'Alto contraste' },
];

export function SettingsPage({ onOpenPasswordDialog }: SettingsPageProps) {
  const styles = useStyles();
  const qc = useQueryClient();
  const {
    sessionUser,
    themeMode,
    setThemeMode,
    accentPreset,
    setAccentPreset,
    reduceTransparency,
    setReduceTransparency,
    zebraRows,
    setZebraRows,
    notificationTimeoutMs,
    setNotificationTimeoutMs,
    dashboardColorPreset,
    setDashboardColorPreset,
    pushBanner,
  } = useAppStore();

  const isAdmin = sessionUser?.role === 'admin';
  const [avatarOpen, setAvatarOpen] = useState(false);

  const { data: sysSettings } = useSystemUiSettingsQuery();
  const saveSystemSettings = useSaveSystemUiSettingsMutation();
  const [sysDraft, setSysDraft] = useState<SystemUiSettings>({
    loginPickerEnabled: true,
    showAvatarsInLogin: true,
    institutionName: 'Hospital Clínico Quirúrgico (Ficticio)',
  });
  const [reseqYear, setReseqYear] = useState(() => String(new Date().getFullYear()));
  const [reseqBusy, setReseqBusy] = useState(false);

  useEffect(() => {
    if (sysSettings) setSysDraft(sysSettings);
  }, [sysSettings]);

  const accentHex = resolveAccentSwatch(accentPreset);

  return (
    <div className={styles.page}>
      <div>
        <Text size={600} weight="semibold" style={{ display: 'block' }}>
          Ajustes
        </Text>
        <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
          Perfil propio, apariencia Fluent Windows 11 y preferencias de lectura
        </Text>
      </div>

      <div className={styles.gridTwo}>
        {/* Mi Perfil y Cuenta (todos los roles) */}
        <Card className={styles.card}>
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <PersonRegular fontSize={20} style={{ color: tokens.colorBrandForeground1 }} />
            <Text size={400} weight="semibold">
              Mi perfil y cuenta
            </Text>
          </div>

          <div style={{ display: 'flex', alignItems: 'center', gap: '14px', flexWrap: 'wrap' }}>
            <Avatar
              size={64}
              name={sessionUser?.displayName || sessionUser?.username || 'Usuario'}
              image={sessionUser?.avatarData ? { src: sessionUser.avatarData } : undefined}
            />
            <div style={{ display: 'flex', flexDirection: 'column', gap: '4px', flex: 1 }}>
              <Text size={400} weight="semibold">
                {sessionUser?.displayName}
              </Text>
              <Text size={200} className="mono-num" style={{ color: tokens.colorNeutralForeground3 }}>
                @{sessionUser?.username}
              </Text>
              <div style={{ display: 'flex', gap: '6px', flexWrap: 'wrap' }}>
                <Badge appearance="tint" color={isAdmin ? 'brand' : 'subtle'}>
                  {isAdmin ? 'Administrador' : 'Solo lectura'}
                </Badge>
                {!isAdmin && (
                  <Badge appearance="outline" color={sessionUser?.canExport ? 'success' : 'subtle'}>
                    {sessionUser?.canExport ? 'Exportación permitida' : 'Sin exportación'}
                  </Badge>
                )}
              </div>
            </div>
          </div>

          <div style={{ display: 'flex', gap: '8px', flexWrap: 'wrap' }}>
            <Button
              size="small"
              appearance="primary"
              icon={<CameraRegular />}
              onClick={() => setAvatarOpen(true)}
            >
              Cambiar foto circular…
            </Button>
            {IS_TAURI_RUNTIME && (
              <Button
                size="small"
                appearance="outline"
                icon={<KeyRegular />}
                onClick={onOpenPasswordDialog}
              >
                Cambiar mi contraseña
              </Button>
            )}
          </div>
        </Card>

        {/* Apariencia y Comportamiento Local (todos los roles) */}
        <Card className={styles.card}>
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <ColorRegular fontSize={20} style={{ color: tokens.colorBrandForeground1 }} />
            <Text size={400} weight="semibold">
              Apariencia y notificaciones
            </Text>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '10px' }}>
            <Field label="Tema Windows 11">
              <Dropdown
                size="small"
                value={themeMode === 'system' ? 'Sistema' : themeMode === 'light' ? 'Claro' : 'Oscuro'}
                selectedOptions={[themeMode]}
                onOptionSelect={(_, d) => d.optionValue && setThemeMode(d.optionValue as ThemeMode)}
              >
                <Option value="system">Sistema</Option>
                <Option value="light">Claro</Option>
                <Option value="dark">Oscuro</Option>
              </Dropdown>
            </Field>

            <Field label="Cierre de avisos">
              <Dropdown
                size="small"
                value={
                  TIMEOUT_OPTIONS.find((o) => Number(o.value) === notificationTimeoutMs)?.label ??
                  '5 segundos'
                }
                selectedOptions={[String(notificationTimeoutMs)]}
                onOptionSelect={(_, d) =>
                  d.optionValue !== undefined && setNotificationTimeoutMs(Number(d.optionValue))
                }
              >
                {TIMEOUT_OPTIONS.map((opt) => (
                  <Option key={opt.value} value={opt.value}>
                    {opt.label}
                  </Option>
                ))}
              </Dropdown>
            </Field>
          </div>

          <Field label="Color de acento global">
            <div className={styles.swatches}>
              {(Object.keys(ACCENT_LABELS) as AccentPreset[]).map((preset) => (
                <Button
                  key={preset}
                  size="small"
                  appearance={accentPreset === preset ? 'primary' : 'outline'}
                  onClick={() => setAccentPreset(preset)}
                >
                  <span
                    style={{
                      width: '10px',
                      height: '10px',
                      borderRadius: '50%',
                      backgroundColor: ACCENT_LABELS[preset].swatch,
                      display: 'inline-block',
                      marginRight: '6px',
                      border: '1px solid rgba(255,255,255,0.4)',
                    }}
                  />
                  {ACCENT_LABELS[preset].label}
                </Button>
              ))}
            </div>
          </Field>

          <Field label="Paleta de gráficos del Dashboard">
            <Dropdown
              size="small"
              value={
                DASHBOARD_PALETTE_OPTIONS.find((o) => o.value === dashboardColorPreset)?.label ??
                'Seguir color de acento'
              }
              selectedOptions={[dashboardColorPreset]}
              onOptionSelect={(_, d) =>
                d.optionValue && setDashboardColorPreset(d.optionValue as DashboardColorPreset)
              }
            >
              {DASHBOARD_PALETTE_OPTIONS.map((o) => (
                <Option key={o.value} value={o.value}>
                  {o.label}
                </Option>
              ))}
            </Dropdown>
          </Field>

          <div style={{ display: 'flex', gap: '16px', flexWrap: 'wrap' }}>
            <Switch
              checked={zebraRows}
              label="Filas alternadas (cebra)"
              onChange={(_, d) => setZebraRows(d.checked)}
            />
            <Switch
              checked={reduceTransparency}
              label="Reducir transparencias Mica"
              onChange={(_, d) => setReduceTransparency(d.checked)}
            />
          </div>

          <Divider />

          <Text size={200} weight="semibold" style={{ color: tokens.colorNeutralForeground3 }}>
            Vista previa en vivo
          </Text>
          <div className={styles.previewShell}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
              <Text size={200} weight="semibold" style={{ color: accentHex }}>
                Área · Médicos (Ejemplo)
              </Text>
              <Badge size="small" color="brand">
                Cuadro
              </Badge>
            </div>
            {[
              { id: '1', name: 'Dra. Elena Ríos', val: '8.450,00' },
              { id: '2', name: 'Dr. Carlos Mena', val: '7.900,00' },
              { id: '3', name: 'Vacante', val: '0,00', muted: true },
            ].map((row, idx) => (
              <div
                key={row.id}
                className={styles.miniRow}
                style={{
                  backgroundColor: row.muted
                    ? tokens.colorNeutralBackground3
                    : zebraRows && idx % 2 === 1
                      ? tokens.colorNeutralBackground1Hover
                      : tokens.colorNeutralBackground1,
                  color: row.muted ? tokens.colorNeutralForeground3 : undefined,
                  fontStyle: row.muted ? 'italic' : 'normal',
                }}
              >
                <span className="mono-num">#{row.id}</span>
                <span>{row.name}</span>
                <span className="mono-num" style={{ textAlign: 'right' }}>
                  {row.val}
                </span>
              </div>
            ))}
          </div>
        </Card>
      </div>

      {/* Configuración de Sistema / Plantilla (solo Administrador) */}
      {isAdmin && (
        <Card className={styles.card}>
          <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
            <ShieldCheckmarkRegular fontSize={20} style={{ color: tokens.colorBrandForeground1 }} />
            <Text size={400} weight="semibold">
              Configuración institucional y tarjetas RRHH (Solo Administrador)
            </Text>
          </div>

          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(260px, 1fr))', gap: '12px', alignItems: 'end' }}>
            <Field label="Nombre visible de la institución">
              <Input
                value={sysDraft.institutionName}
                onChange={(_, d) => setSysDraft((s) => ({ ...s, institutionName: d.value }))}
              />
            </Field>
            <Switch
              checked={sysDraft.loginPickerEnabled}
              label="Mostrar tarjetas de perfiles en pantalla de inicio"
              onChange={(_, d) =>
                setSysDraft((s) => ({ ...s, loginPickerEnabled: d.checked }))
              }
            />
            <Switch
              checked={sysDraft.showAvatarsInLogin}
              label="Mostrar avatares circulares en tarjetas de acceso"
              onChange={(_, d) =>
                setSysDraft((s) => ({ ...s, showAvatarsInLogin: d.checked }))
              }
            />
          </div>

          <div style={{ display: 'flex', gap: '10px', flexWrap: 'wrap', alignItems: 'center' }}>
            <Button
              appearance="primary"
              size="small"
              icon={<CheckmarkRegular />}
              disabled={saveSystemSettings.isPending}
              onClick={async () => {
                try {
                  await saveSystemSettings.mutateAsync(sysDraft);
                  pushBanner({
                    intent: 'success',
                    title: 'Configuración institucional guardada',
                    body: 'Los ajustes de acceso e institución se aplicaron correctamente.',
                  });
                } catch (err) {
                  pushBanner({
                    intent: 'error',
                    title: 'Error guardando ajustes',
                    body: err instanceof Error ? err.message : 'No se pudieron guardar los ajustes.',
                  });
                }
              }}
            >
              Guardar configuración de acceso
            </Button>

            <Divider vertical style={{ height: '24px' }} />

            <Input
              size="small"
              type="number"
              className="mono-num"
              value={reseqYear}
              onChange={(_, d) => setReseqYear(d.value)}
              style={{ width: '90px' }}
              aria-label="Año a reajustar"
            />
            <Button
              size="small"
              appearance="outline"
              icon={<ArrowClockwiseRegular />}
              disabled={reseqBusy}
              onClick={async () => {
                const y = Number.parseInt(reseqYear, 10);
                if (!Number.isFinite(y) || y < 2000 || y > 2100) {
                  pushBanner({
                    intent: 'error',
                    title: 'Año inválido',
                    body: 'Indique un año entre 2000 y 2100.',
                  });
                  return;
                }
                setReseqBusy(true);
                try {
                  const updated = await dataAdapter.resequenceCardIds(y);
                  qc.invalidateQueries({ queryKey: ['workers'] });
                  qc.invalidateQueries({ queryKey: ['audit'] });
                  pushBanner({
                    intent: 'success',
                    title: `Tarjetas RRHH reajustadas (${y})`,
                    body: `Se renumeraron ${updated} plazas ocupadas de meses abiertos en orden consecutivo.`,
                  });
                } catch (err) {
                  pushBanner({
                    intent: 'error',
                    title: 'No se pudieron reajustar tarjetas',
                    body: err instanceof Error ? err.message : 'Error reajustando IDs.',
                  });
                } finally {
                  setReseqBusy(false);
                }
              }}
            >
              Reajustar consecutivos del año
            </Button>
          </div>
        </Card>
      )}

      <AvatarCropModal
        open={avatarOpen}
        initialAvatar={sessionUser?.avatarData ?? null}
        displayName={sessionUser?.displayName || sessionUser?.username || 'Usuario'}
        onClose={() => setAvatarOpen(false)}
        onConfirm={async (dataUrl) => {
          await dataAdapter.updateOwnAvatar(dataUrl);
          qc.invalidateQueries({ queryKey: qk.loginProfiles });
          qc.invalidateQueries({ queryKey: qk.users });
          pushBanner({
            intent: 'success',
            title: 'Foto de perfil actualizada',
            body: dataUrl
              ? 'Su avatar circular se guardó correctamente.'
              : 'Se restableció el avatar por iniciales.',
          });
        }}
      />
    </div>
  );
}
