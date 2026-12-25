import { useEffect, useMemo, useState } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Dropdown,
  Field,
  FluentProvider,
  Input,
  makeStyles,
  MessageBar,
  MessageBarActions,
  MessageBarBody,
  MessageBarTitle,
  Option,
  Popover,
  PopoverSurface,
  PopoverTrigger,
  Switch,
  Text,
  tokens,
  Tooltip,
} from '@fluentui/react-components';
import {
  ArrowTrendingLinesRegular,
  BoardRegular,
  CalendarMonthRegular,
  ColorRegular,
  DismissRegular,
  KeyRegular,
  NavigationRegular,
  PeopleTeamRegular,
  ShieldCheckmarkRegular,
  SignOutRegular,
  WrenchRegular,
} from '@fluentui/react-icons';
import { AppIcon } from './components/AppIcon';
import { AuthGate } from './components/AuthGate';
import { DashboardPage } from './pages/DashboardPage';
import { PlantillaPage } from './pages/PlantillaPage';
import { ComparativoPage } from './pages/ComparativoPage';
import { AuditoriaPage } from './pages/AuditoriaPage';
import { MesesPage } from './pages/MesesPage';
import { AdminPage } from './pages/AdminPage';
import {
  ACCENT_LABELS,
  buildFluentTheme,
  resolveEffectiveMode,
  type AccentPreset,
  type ThemeMode,
} from './theme/fluentTheme';
import { useAppStore, type NavRoute } from './store/useAppStore';
import { dataAdapter, IS_TAURI_RUNTIME } from './api/adapter';
import { APP_BUILD, APP_VERSION, type SessionInfo } from './api/types';

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      staleTime: 1000 * 30,
      refetchOnWindowFocus: false,
    },
  },
});

const useStyles = makeStyles({
  shell: {
    display: 'flex',
    height: '100vh',
    width: '100vw',
    overflow: 'hidden',
  },
  sidebar: {
    display: 'flex',
    flexDirection: 'column',
    borderRight: `1px solid ${tokens.colorNeutralStroke2}`,
    padding: '12px 10px',
    gap: '8px',
    flexShrink: 0,
    transition: 'width 160ms ease',
  },
  brandRow: {
    display: 'flex',
    alignItems: 'center',
    gap: '10px',
    padding: '4px 6px 10px 6px',
  },
  navList: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    flex: 1,
  },
  navBtn: {
    justifyContent: 'flex-start',
    height: '36px',
    padding: '0 10px',
    borderRadius: '6px',
    whiteSpace: 'nowrap',
  },
  sidebarFooter: {
    display: 'flex',
    flexDirection: 'column',
    gap: '6px',
    paddingTop: '10px',
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
    fontSize: '12px',
  },
  mainCol: {
    flex: 1,
    display: 'flex',
    flexDirection: 'column',
    minWidth: 0,
    height: '100%',
  },
  topHeader: {
    height: '48px',
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    padding: '0 16px',
    borderBottom: `1px solid ${tokens.colorNeutralStroke2}`,
    flexShrink: 0,
    gap: '12px',
  },
  bannersWrap: {
    display: 'flex',
    flexDirection: 'column',
    gap: '6px',
    padding: '10px 16px 0 16px',
    flexShrink: 0,
  },
  content: {
    flex: 1,
    minHeight: 0,
    padding: '14px 16px 16px 16px',
    overflow: 'hidden',
  },
});

const NAV_ITEMS: Array<{ key: NavRoute; label: string; icon: React.ReactElement; adminOnly?: boolean }> = [
  { key: 'dashboard', label: 'Dashboard', icon: <BoardRegular fontSize={18} /> },
  { key: 'plantilla', label: 'Plantilla / Nómina', icon: <PeopleTeamRegular fontSize={18} /> },
  { key: 'comparativo', label: 'Comparativo', icon: <ArrowTrendingLinesRegular fontSize={18} /> },
  { key: 'auditoria', label: 'Auditoría', icon: <ShieldCheckmarkRegular fontSize={18} /> },
  { key: 'meses', label: 'Meses', icon: <CalendarMonthRegular fontSize={18} /> },
  { key: 'administracion', label: 'Administración', icon: <WrenchRegular fontSize={18} />, adminOnly: true },
];

function WorkspaceShell() {
  const styles = useStyles();
  const {
    sessionUser,
    setSession,
    themeMode,
    setThemeMode,
    accentPreset,
    setAccentPreset,
    reduceTransparency,
    setReduceTransparency,
    activeRoute,
    setActiveRoute,
    sidebarCollapsed,
    toggleSidebar,
    banners,
    dismissBanner,
    pushBanner,
  } = useAppStore();

  const [prefersDark, setPrefersDark] = useState<boolean>(() =>
    typeof window !== 'undefined' && window.matchMedia
      ? window.matchMedia('(prefers-color-scheme: dark)').matches
      : false
  );

  // Cambio de contraseña propia desde el menú de sesión
  const [pwdDialogOpen, setPwdDialogOpen] = useState(false);
  const [curPwd, setCurPwd] = useState('');
  const [newPwd, setNewPwd] = useState('');
  const [confirmPwd, setConfirmPwd] = useState('');
  const [pwdError, setPwdError] = useState<string | null>(null);
  const [newRecovery, setNewRecovery] = useState<string | null>(null);
  const [savingPwd, setSavingPwd] = useState(false);

  useEffect(() => {
    if (typeof window === 'undefined' || !window.matchMedia) return;
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    const onChange = (e: MediaQueryListEvent) => setPrefersDark(e.matches);
    media.addEventListener('change', onChange);
    return () => media.removeEventListener('change', onChange);
  }, []);

  const effectiveMode = useMemo(
    () => resolveEffectiveMode(themeMode, prefersDark),
    [themeMode, prefersDark]
  );
  const fluentTheme = useMemo(
    () => buildFluentTheme(effectiveMode, accentPreset),
    [effectiveMode, accentPreset]
  );

  // Asegurar que lector jamás permanezca en Administración
  useEffect(() => {
    if (sessionUser?.role === 'reader' && activeRoute === 'administracion') {
      setActiveRoute('dashboard');
    }
  }, [sessionUser, activeRoute, setActiveRoute]);

  const handleAuthenticated = (session: SessionInfo) => {
    setSession(session);
    queryClient.invalidateQueries();
  };

  const handleLogout = async () => {
    try {
      await dataAdapter.logout();
    } catch {
      setSession(null);
    }
    queryClient.clear();
  };

  const handleChangeOwnPassword = async (e: React.FormEvent) => {
    e.preventDefault();
    setPwdError(null);
    if (!curPwd || newPwd.length < 8) {
      setPwdError('Ingrese la clave actual y una nueva de al menos 8 caracteres.');
      return;
    }
    if (newPwd !== confirmPwd) {
      setPwdError('Las contraseñas nuevas no coinciden.');
      return;
    }
    setSavingPwd(true);
    try {
      const res = await dataAdapter.changePassword(curPwd, newPwd);
      setNewRecovery(res.newRecoveryCode);
      setCurPwd('');
      setNewPwd('');
      setConfirmPwd('');
      pushBanner({
        intent: 'success',
        title: 'Contraseña actualizada',
        body: 'Se cerraron las demás sesiones activas y se generó un nuevo código de recuperación.',
      });
    } catch (err) {
      setPwdError(err instanceof Error ? err.message : 'No se pudo cambiar la contraseña.');
    } finally {
      setSavingPwd(false);
    }
  };

  const shellClass = reduceTransparency
    ? effectiveMode === 'dark'
      ? 'app-solid-dark'
      : 'app-solid-light'
    : effectiveMode === 'dark'
      ? 'app-mica-dark'
      : 'app-mica-light';

  const sidebarBg = reduceTransparency
    ? tokens.colorNeutralBackground2
    : effectiveMode === 'dark'
      ? 'rgba(24, 30, 36, 0.72)'
      : 'rgba(255, 255, 255, 0.68)';

  const topBarBg = reduceTransparency
    ? tokens.colorNeutralBackground1
    : effectiveMode === 'dark'
      ? 'rgba(24, 30, 36, 0.65)'
      : 'rgba(255, 255, 255, 0.62)';

  const visibleNav = NAV_ITEMS.filter((n) => !n.adminOnly || sessionUser?.role === 'admin');

  return (
    <FluentProvider theme={fluentTheme} style={{ height: '100%' }}>
      <div className={shellClass} style={{ height: '100vh', width: '100vw' }}>
        {!sessionUser || sessionUser.mustChangePassword ? (
          <AuthGate
            onAuthenticated={handleAuthenticated}
            forceChangeSession={sessionUser?.mustChangePassword ? { user: sessionUser, token: useAppStore.getState().sessionToken ?? '', expiresAt: '' } : null}
            onLogout={handleLogout}
          />
        ) : (
          <div className={styles.shell}>
            {/* Panel lateral Windows 11 */}
            <aside
              className={styles.sidebar}
              style={{
                width: sidebarCollapsed ? '64px' : '232px',
                backgroundColor: sidebarBg,
                backdropFilter: reduceTransparency ? undefined : 'blur(20px)',
              }}
            >
              <div className={styles.brandRow}>
                <AppIcon size={sidebarCollapsed ? 32 : 38} />
                {!sidebarCollapsed && (
                  <div style={{ overflow: 'hidden' }}>
                    <Text weight="semibold" size={400} style={{ display: 'block', whiteSpace: 'nowrap' }}>
                      RH Salud Tauri
                    </Text>
                    <Text size={100} style={{ color: tokens.colorNeutralForeground3 }}>
                      v{APP_VERSION}
                    </Text>
                  </div>
                )}
              </div>

              <nav className={styles.navList}>
                {visibleNav.map((item) => {
                  const active = activeRoute === item.key;
                  const btn = (
                    <Button
                      key={item.key}
                      appearance={active ? 'subtle' : 'transparent'}
                      icon={item.icon}
                      className={styles.navBtn}
                      onClick={() => setActiveRoute(item.key)}
                      style={{
                        backgroundColor: active ? tokens.colorSubtleBackgroundSelected : undefined,
                        color: active ? tokens.colorBrandForeground1 : undefined,
                        fontWeight: active ? 600 : 400,
                        justifyContent: sidebarCollapsed ? 'center' : 'flex-start',
                      }}
                    >
                      {!sidebarCollapsed && item.label}
                    </Button>
                  );
                  return sidebarCollapsed ? (
                    <Tooltip key={item.key} content={item.label} relationship="label" positioning="after">
                      {btn}
                    </Tooltip>
                  ) : (
                    btn
                  );
                })}
              </nav>

              <div className={styles.sidebarFooter}>
                {!sidebarCollapsed && (
                  <div style={{ padding: '0 6px' }}>
                    <Text
                      size={200}
                      weight="semibold"
                      style={{ display: 'block', whiteSpace: 'nowrap', overflow: 'hidden', textOverflow: 'ellipsis' }}
                    >
                      {sessionUser.displayName}
                    </Text>
                    <Text size={100} style={{ color: tokens.colorNeutralForeground3 }}>
                      {sessionUser.role === 'admin'
                        ? 'Administrador'
                        : sessionUser.canExport
                          ? 'Lector (exportar sí)'
                          : 'Lector (sin exportar)'}
                    </Text>
                  </div>
                )}
                {IS_TAURI_RUNTIME && (
                  <Button
                    size="small"
                    appearance="subtle"
                    icon={<KeyRegular />}
                    onClick={() => {
                      setPwdError(null);
                      setNewRecovery(null);
                      setPwdDialogOpen(true);
                    }}
                    style={{ justifyContent: sidebarCollapsed ? 'center' : 'flex-start' }}
                  >
                    {!sidebarCollapsed && 'Cambiar clave'}
                  </Button>
                )}
                <Button
                  size="small"
                  appearance="subtle"
                  icon={<SignOutRegular />}
                  onClick={handleLogout}
                  style={{ justifyContent: sidebarCollapsed ? 'center' : 'flex-start' }}
                >
                  {!sidebarCollapsed && 'Cerrar sesión'}
                </Button>
              </div>
            </aside>

            {/* Área principal */}
            <div className={styles.mainCol}>
              <header
                className={styles.topHeader}
                style={{
                  backgroundColor: topBarBg,
                  backdropFilter: reduceTransparency ? undefined : 'blur(18px)',
                }}
              >
                <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                  <Button
                    size="small"
                    appearance="subtle"
                    icon={<NavigationRegular />}
                    onClick={toggleSidebar}
                    aria-label="Contraer menú"
                  />
                  <Text weight="semibold" size={300}>
                    {visibleNav.find((n) => n.key === activeRoute)?.label}
                  </Text>
                </div>

                <div style={{ display: 'flex', alignItems: 'center', gap: '8px' }}>
                  <Text size={100} style={{ color: tokens.colorNeutralForeground3 }}>
                    v{APP_VERSION} · {APP_BUILD}
                  </Text>

                  <Popover withArrow positioning="below-end">
                    <PopoverTrigger disableButtonEnhancement>
                      <Button size="small" appearance="subtle" icon={<ColorRegular />}>
                        Apariencia
                      </Button>
                    </PopoverTrigger>
                    <PopoverSurface>
                      <div style={{ display: 'flex', flexDirection: 'column', gap: '10px', minWidth: '220px' }}>
                        <Text weight="semibold" size={300}>
                          Tema Fluent Windows 11
                        </Text>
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

                        <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
                          Acento
                        </Text>
                        <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '6px' }}>
                          {(Object.keys(ACCENT_LABELS) as AccentPreset[]).map((preset) => (
                            <Button
                              key={preset}
                              size="small"
                              appearance={accentPreset === preset ? 'primary' : 'outline'}
                              onClick={() => setAccentPreset(preset)}
                            >
                              {ACCENT_LABELS[preset].label}
                            </Button>
                          ))}
                        </div>

                        <Switch
                          checked={reduceTransparency}
                          label="Reducir transparencias"
                          onChange={(_, d) => setReduceTransparency(d.checked)}
                        />
                      </div>
                    </PopoverSurface>
                  </Popover>
                </div>
              </header>

              {banners.length > 0 && (
                <div className={styles.bannersWrap}>
                  {banners.map((b) => (
                    <MessageBar key={b.id} intent={b.intent}>
                      <MessageBarBody>
                        <MessageBarTitle>{b.title}</MessageBarTitle>
                        {b.body}
                      </MessageBarBody>
                      <MessageBarActions
                        containerAction={
                          <Button
                            appearance="transparent"
                            icon={<DismissRegular />}
                            aria-label="Cerrar notificación"
                            onClick={() => dismissBanner(b.id)}
                          />
                        }
                      />
                    </MessageBar>
                  ))}
                </div>
              )}

              <main className={styles.content}>
                {activeRoute === 'dashboard' && <DashboardPage effectiveMode={effectiveMode} />}
                {activeRoute === 'plantilla' && <PlantillaPage />}
                {activeRoute === 'comparativo' && <ComparativoPage />}
                {activeRoute === 'auditoria' && <AuditoriaPage />}
                {activeRoute === 'meses' && <MesesPage />}
                {activeRoute === 'administracion' && sessionUser.role === 'admin' && <AdminPage />}
              </main>
            </div>
          </div>
        )}
      </div>

      <Dialog open={pwdDialogOpen} onOpenChange={(_, d) => !d.open && setPwdDialogOpen(false)}>
        <DialogSurface style={{ maxWidth: '420px' }}>
          <form onSubmit={handleChangeOwnPassword}>
            <DialogBody>
              <DialogTitle>Cambiar contraseña</DialogTitle>
              <DialogContent style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>
                {pwdError && (
                  <MessageBar intent="error">
                    <MessageBarBody>{pwdError}</MessageBarBody>
                  </MessageBar>
                )}
                {newRecovery ? (
                  <MessageBar intent="success" layout="multiline">
                    <MessageBarBody>
                      <MessageBarTitle>Nuevo código de recuperación (única vista)</MessageBarTitle>
                      Guarde este código: <strong className="mono-num">{newRecovery}</strong>
                    </MessageBarBody>
                  </MessageBar>
                ) : (
                  <>
                    <Field label="Contraseña actual *">
                      <Input
                        type="password"
                        value={curPwd}
                        onChange={(_, d) => setCurPwd(d.value)}
                        autoComplete="current-password"
                      />
                    </Field>
                    <Field label="Nueva contraseña (mín. 8 caracteres) *">
                      <Input
                        type="password"
                        value={newPwd}
                        onChange={(_, d) => setNewPwd(d.value)}
                        autoComplete="new-password"
                      />
                    </Field>
                    <Field label="Confirmar nueva contraseña *">
                      <Input
                        type="password"
                        value={confirmPwd}
                        onChange={(_, d) => setConfirmPwd(d.value)}
                        autoComplete="new-password"
                      />
                    </Field>
                  </>
                )}
              </DialogContent>
              <DialogActions>
                <Button appearance="secondary" onClick={() => setPwdDialogOpen(false)}>
                  {newRecovery ? 'Cerrar' : 'Cancelar'}
                </Button>
                {!newRecovery && (
                  <Button type="submit" appearance="primary" disabled={savingPwd}>
                    {savingPwd ? 'Guardando…' : 'Actualizar'}
                  </Button>
                )}
              </DialogActions>
            </DialogBody>
          </form>
        </DialogSurface>
      </Dialog>
    </FluentProvider>
  );
}

export default function App() {
  return (
    <QueryClientProvider client={queryClient}>
      <WorkspaceShell />
    </QueryClientProvider>
  );
}
