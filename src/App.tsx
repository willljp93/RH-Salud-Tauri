import { useEffect, useMemo, useState } from 'react';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import {
  Avatar,
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  FluentProvider,
  Input,
  makeStyles,
  MessageBar,
  MessageBarActions,
  MessageBarBody,
  MessageBarTitle,
  Text,
  tokens,
  Tooltip,
} from '@fluentui/react-components';
import {
  ArrowTrendingLinesRegular,
  BoardRegular,
  CalendarMonthRegular,
  DismissRegular,
  KeyRegular,
  NavigationRegular,
  PeopleTeamRegular,
  SettingsRegular,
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
import { SettingsPage } from './pages/SettingsPage';
import {
  buildFluentTheme,
  resolveAccentRgb,
  resolveAccentSwatch,
  resolveEffectiveMode,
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
  { key: 'settings', label: 'Ajustes', icon: <SettingsRegular fontSize={18} /> },
];

function WorkspaceShell() {
  const styles = useStyles();
  const {
    sessionUser,
    setSession,
    themeMode,
    accentPreset,
    reduceTransparency,
    notificationTimeoutMs,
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

  // Sincronizar color de acento global en variables CSS (tablas, barras, Mica y scrollbars)
  useEffect(() => {
    if (typeof document === 'undefined') return;
    document.documentElement.style.setProperty('--accent-hex', resolveAccentSwatch(accentPreset));
    document.documentElement.style.setProperty('--accent-rgb', resolveAccentRgb(accentPreset));
  }, [accentPreset]);

  // Auto-ocultado configurable de notificaciones no persistentes
  useEffect(() => {
    if (!notificationTimeoutMs || notificationTimeoutMs <= 0) return;
    const timers: number[] = [];
    for (const b of banners) {
      if (b.persistent) continue;
      const t = window.setTimeout(() => {
        dismissBanner(b.id);
      }, notificationTimeoutMs);
      timers.push(t);
    }
    return () => {
      for (const t of timers) window.clearTimeout(t);
    };
  }, [banners, notificationTimeoutMs, dismissBanner]);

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

  const baseShellClass = reduceTransparency
    ? effectiveMode === 'dark'
      ? 'app-solid-dark'
      : 'app-solid-light'
    : effectiveMode === 'dark'
      ? 'app-mica-dark'
      : 'app-mica-light';
  const shellClass = reduceTransparency ? baseShellClass : `${baseShellClass} mica-glass-on`;
  const accentHex = resolveAccentSwatch(accentPreset);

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
                        backgroundColor: active ? `rgba(${resolveAccentRgb(accentPreset)}, ${effectiveMode === 'dark' ? 0.22 : 0.12})` : undefined,
                        color: active ? tokens.colorBrandForeground1 : undefined,
                        borderLeft: active ? `3px solid ${accentHex}` : '3px solid transparent',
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
                <button
                  type="button"
                  onClick={() => setActiveRoute('settings')}
                  title="Abrir Ajustes y perfil"
                  style={{
                    display: 'flex',
                    alignItems: 'center',
                    justifyContent: sidebarCollapsed ? 'center' : 'flex-start',
                    gap: '8px',
                    padding: '4px 6px',
                    borderRadius: '6px',
                    border: 'none',
                    background: 'transparent',
                    color: 'inherit',
                    cursor: 'pointer',
                    textAlign: 'left',
                    width: '100%',
                  }}
                >
                  <Avatar
                    size={sidebarCollapsed ? 32 : 36}
                    name={sessionUser.displayName || sessionUser.username}
                    image={sessionUser.avatarData ? { src: sessionUser.avatarData } : undefined}
                  />
                  {!sidebarCollapsed && (
                    <div style={{ overflow: 'hidden', flex: 1 }}>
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
                </button>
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
                {activeRoute === 'settings' && (
                  <SettingsPage
                    onOpenPasswordDialog={() => {
                      setPwdError(null);
                      setNewRecovery(null);
                      setPwdDialogOpen(true);
                    }}
                  />
                )}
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
