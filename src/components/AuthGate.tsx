import { useEffect, useState } from 'react';
import {
  Button,
  Card,
  Divider,
  Field,
  Input,
  makeStyles,
  MessageBar,
  MessageBarBody,
  MessageBarTitle,
  Text,
  tokens,
} from '@fluentui/react-components';
import {
  CheckmarkCircleRegular,
  CopyRegular,
  KeyResetRegular,
  KeyRegular,
  PersonAddRegular,
  PersonRegular,
  ShieldLockRegular,
  SignOutRegular,
} from '@fluentui/react-icons';
import { AppIcon } from './AppIcon';
import { dataAdapter, IS_TAURI_RUNTIME } from '../api/adapter';
import { APP_BUILD, APP_VERSION, type SessionInfo } from '../api/types';

const useStyles = makeStyles({
  backdrop: {
    height: '100vh',
    width: '100vw',
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    padding: '24px',
  },
  card: {
    width: '100%',
    maxWidth: '470px',
    padding: '28px',
    display: 'flex',
    flexDirection: 'column',
    gap: '16px',
    borderRadius: '8px',
    boxShadow: tokens.shadow16,
  },
  brandHeader: {
    display: 'flex',
    alignItems: 'center',
    gap: '14px',
  },
  brandTitles: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
  },
  form: {
    display: 'flex',
    flexDirection: 'column',
    gap: '12px',
  },
  previewRow: {
    display: 'flex',
    flexDirection: 'column',
    gap: '8px',
  },
  previewButtons: {
    display: 'grid',
    gridTemplateColumns: '1fr 1fr',
    gap: '8px',
  },
  recoveryBox: {
    padding: '12px',
    borderRadius: '6px',
    border: `1px solid ${tokens.colorBrandStroke1}`,
    backgroundColor: tokens.colorSubtleBackgroundSelected,
    display: 'flex',
    flexDirection: 'column',
    gap: '8px',
  },
  metaFooter: {
    display: 'flex',
    justifyContent: 'space-between',
    fontSize: '12px',
    color: tokens.colorNeutralForeground3,
    paddingTop: '4px',
  },
});

interface AuthGateProps {
  onAuthenticated: (session: SessionInfo) => void;
  forceChangeSession?: SessionInfo | null;
  onLogout?: () => void;
}

type AuthMode =
  | 'checking'
  | 'bootstrap'
  | 'login'
  | 'recover'
  | 'force_change'
  | 'show_recovery_once';

export function AuthGate({ onAuthenticated, forceChangeSession, onLogout }: AuthGateProps) {
  const styles = useStyles();
  const [mode, setMode] = useState<AuthMode>(
    forceChangeSession ? 'force_change' : IS_TAURI_RUNTIME ? 'checking' : 'login'
  );

  const [username, setUsername] = useState(forceChangeSession?.user.username ?? '');
  const [displayName, setDisplayName] = useState('');
  const [password, setPassword] = useState('');
  const [confirmPassword, setConfirmPassword] = useState('');
  const [recoveryInput, setRecoveryInput] = useState('');
  const [needsCurrentPasswordInput, setNeedsCurrentPasswordInput] = useState(
    Boolean(forceChangeSession)
  );

  const [pendingSession, setPendingSession] = useState<SessionInfo | null>(
    forceChangeSession ?? null
  );
  const [oneTimeRecoveryCode, setOneTimeRecoveryCode] = useState<string | null>(null);
  const [copiedCode, setCopiedCode] = useState(false);

  const [error, setError] = useState<string | null>(null);
  const [infoMsg, setInfoMsg] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  useEffect(() => {
    if (forceChangeSession) {
      setPendingSession(forceChangeSession);
      setUsername(forceChangeSession.user.username);
      setMode((prev) => (prev === 'show_recovery_once' ? prev : 'force_change'));
      return;
    }
    if (!IS_TAURI_RUNTIME) return;
    let active = true;
    dataAdapter
      .checkFirstRun()
      .then((needsSetup) => {
        if (active) setMode(needsSetup ? 'bootstrap' : 'login');
      })
      .catch((err) => {
        if (active) {
          setMode('login');
          setError(err instanceof Error ? err.message : 'Error comprobando estado inicial.');
        }
      });
    return () => {
      active = false;
    };
  }, [forceChangeSession]);

  const handleBootstrap = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!username.trim() || !displayName.trim()) {
      setError('Complete usuario y nombre visible del administrador inicial.');
      return;
    }
    if (password.length < 8) {
      setError('La contraseña inicial debe tener al menos 8 caracteres.');
      return;
    }
    if (password !== confirmPassword) {
      setError('Las contraseñas no coinciden.');
      return;
    }
    setLoading(true);
    try {
      const res = await dataAdapter.bootstrapAdmin(username.trim(), displayName.trim(), password);
      setPendingSession(res.session);
      setOneTimeRecoveryCode(res.recoveryCode);
      setCopiedCode(false);
      setPassword('');
      setConfirmPassword('');
      setMode('show_recovery_once');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'No se pudo crear el administrador inicial.');
    } finally {
      setLoading(false);
    }
  };

  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setInfoMsg(null);
    if (!username.trim() || !password) {
      setError('Ingrese usuario y contraseña.');
      return;
    }
    setLoading(true);
    try {
      const session = await dataAdapter.login(username.trim(), password);
      if (session.user.mustChangePassword) {
        const { useAppStore } = await import('../store/useAppStore');
        useAppStore.getState().setSession(session);
        setPendingSession(session);
        setNeedsCurrentPasswordInput(false);
        setRecoveryInput('');
        setConfirmPassword('');
        setMode('force_change');
      } else {
        onAuthenticated(session);
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'No se pudo iniciar sesión.');
    } finally {
      setLoading(false);
    }
  };

  const handleForceChange = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!pendingSession) {
      setMode('login');
      return;
    }
    if (!password) {
      setError('Ingrese su contraseña actual o temporal.');
      return;
    }
    const newPwd = recoveryInput;
    if (newPwd.length < 8) {
      setError('La nueva contraseña debe tener al menos 8 caracteres.');
      return;
    }
    if (newPwd === password) {
      setError('La nueva contraseña debe ser diferente a la actual o temporal.');
      return;
    }
    if (newPwd !== confirmPassword) {
      setError('La confirmación de nueva contraseña no coincide.');
      return;
    }
    setLoading(true);
    try {
      const res = await dataAdapter.changePassword(password, newPwd);
      const updatedUser = await dataAdapter.validateSession();
      setPendingSession({ ...pendingSession, user: updatedUser });
      setOneTimeRecoveryCode(res.newRecoveryCode);
      setCopiedCode(false);
      setPassword('');
      setRecoveryInput('');
      setConfirmPassword('');
      setNeedsCurrentPasswordInput(false);
      setMode('show_recovery_once');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'No se pudo actualizar la contraseña.');
    } finally {
      setLoading(false);
    }
  };

  const handleRecover = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!username.trim() || !recoveryInput.trim()) {
      setError('Ingrese usuario y código de recuperación.');
      return;
    }
    if (password.length < 8) {
      setError('La nueva contraseña debe tener al menos 8 caracteres.');
      return;
    }
    if (password !== confirmPassword) {
      setError('Las contraseñas no coinciden.');
      return;
    }
    setLoading(true);
    try {
      const res = await dataAdapter.recoverPassword(
        username.trim(),
        recoveryInput.trim(),
        password
      );
      setPendingSession(null);
      setOneTimeRecoveryCode(res.newRecoveryCode);
      setCopiedCode(false);
      setPassword('');
      setConfirmPassword('');
      setRecoveryInput('');
      setInfoMsg(
        'Contraseña restablecida. El código anterior quedó invalidado y se generó un nuevo código de recuperación de un solo uso.'
      );
      setMode('show_recovery_once');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Código de recuperación inválido.');
    } finally {
      setLoading(false);
    }
  };

  const handlePreviewEnter = async (role: 'admin' | 'reader', canExport = true) => {
    setError(null);
    setLoading(true);
    try {
      const user = await dataAdapter.previewLoginByRole(role, canExport);
      onAuthenticated({
        user,
        token: `preview-${user.id}`,
        expiresAt: new Date(Date.now() + 12 * 3600 * 1000).toISOString(),
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Error al iniciar vista previa.');
    } finally {
      setLoading(false);
    }
  };

  const copyRecovery = async () => {
    if (!oneTimeRecoveryCode) return;
    try {
      await navigator.clipboard.writeText(oneTimeRecoveryCode);
      setCopiedCode(true);
    } catch {
      setCopiedCode(false);
    }
  };

  return (
    <div className={styles.backdrop}>
      <Card className={styles.card}>
        <div className={styles.brandHeader}>
          <AppIcon size={58} />
          <div className={styles.brandTitles}>
            <Text size={600} weight="semibold">
              RH Salud Tauri
            </Text>
            <Text size={200} style={{ color: tokens.colorNeutralForeground3 }}>
              Gestión de Plantilla y Nómina Hospitalaria
            </Text>
          </div>
        </div>

        {!IS_TAURI_RUNTIME && (
          <MessageBar intent="info" layout="multiline">
            <MessageBarBody>
              <MessageBarTitle>Acceso de vista previa web</MessageBarTitle>
              Entorno interactivo con datos 100% ficticios. En la app Windows real no existe modo demo ni claves prellenadas.
            </MessageBarBody>
          </MessageBar>
        )}

        {error && (
          <MessageBar intent="error" layout="multiline">
            <MessageBarBody>{error}</MessageBarBody>
          </MessageBar>
        )}

        {infoMsg && (
          <MessageBar intent="success" layout="multiline">
            <MessageBarBody>{infoMsg}</MessageBarBody>
          </MessageBar>
        )}

        {mode === 'checking' && (
          <Text size={300}>Verificando base SQLite local…</Text>
        )}

        {mode === 'bootstrap' && (
          <form className={styles.form} onSubmit={handleBootstrap}>
            <MessageBar intent="warning" layout="multiline">
              <MessageBarBody>
                <MessageBarTitle>Primer arranque — Administrador inicial</MessageBarTitle>
                No existen usuarios en la base SQLite local. Cree la cuenta Administradora inicial. Se generará un código único de recuperación.
              </MessageBarBody>
            </MessageBar>
            <Field label="Usuario administrador *">
              <Input
                contentBefore={<PersonAddRegular />}
                value={username}
                onChange={(_, d) => setUsername(d.value)}
                placeholder="Ej. admin.hospital"
                autoComplete="username"
              />
            </Field>
            <Field label="Nombre visible *">
              <Input
                value={displayName}
                onChange={(_, d) => setDisplayName(d.value)}
                placeholder="Ej. Lic. Recursos Humanos"
              />
            </Field>
            <Field label="Contraseña (mín. 8 caracteres) *">
              <Input
                type="password"
                contentBefore={<KeyRegular />}
                value={password}
                onChange={(_, d) => setPassword(d.value)}
                autoComplete="new-password"
              />
            </Field>
            <Field label="Confirmar contraseña *">
              <Input
                type="password"
                contentBefore={<KeyRegular />}
                value={confirmPassword}
                onChange={(_, d) => setConfirmPassword(d.value)}
                autoComplete="new-password"
              />
            </Field>
            <Button type="submit" appearance="primary" disabled={loading} icon={<ShieldLockRegular />}>
              {loading ? 'Creando cuenta…' : 'Crear administrador inicial'}
            </Button>
          </form>
        )}

        {mode === 'login' && (
          <form className={styles.form} onSubmit={handleLogin}>
            <Field label="Usuario">
              <Input
                contentBefore={<PersonRegular />}
                value={username}
                onChange={(_, d) => setUsername(d.value)}
                placeholder="Ej. usuario.institucional"
                autoComplete="username"
              />
            </Field>
            <Field label="Contraseña">
              <Input
                type="password"
                contentBefore={<KeyRegular />}
                value={password}
                onChange={(_, d) => setPassword(d.value)}
                placeholder="Sin clave prellenada"
                autoComplete="current-password"
              />
            </Field>
            <Button type="submit" appearance="primary" disabled={loading} icon={<ShieldLockRegular />}>
              {loading ? 'Verificando…' : 'Iniciar sesión'}
            </Button>
            {IS_TAURI_RUNTIME && (
              <Button
                type="button"
                appearance="subtle"
                size="small"
                icon={<KeyResetRegular />}
                onClick={() => {
                  setError(null);
                  setInfoMsg(null);
                  setPassword('');
                  setConfirmPassword('');
                  setRecoveryInput('');
                  setMode('recover');
                }}
              >
                Usar código de recuperación de un solo uso
              </Button>
            )}
          </form>
        )}

        {mode === 'recover' && (
          <form className={styles.form} onSubmit={handleRecover}>
            <MessageBar intent="info" layout="multiline">
              <MessageBarBody>
                <MessageBarTitle>Recuperación local sin correo</MessageBarTitle>
                Introduzca el código de recuperación entregado al crear la cuenta. Se consumirá y se emitirá uno nuevo.
              </MessageBarBody>
            </MessageBar>
            <Field label="Usuario *">
              <Input
                contentBefore={<PersonRegular />}
                value={username}
                onChange={(_, d) => setUsername(d.value)}
                autoComplete="username"
              />
            </Field>
            <Field label="Código de recuperación *">
              <Input
                className="mono-num"
                value={recoveryInput}
                onChange={(_, d) => setRecoveryInput(d.value)}
                placeholder="RH-XXXX-XXXX-XXXX"
              />
            </Field>
            <Field label="Nueva contraseña (mín. 8 caracteres) *">
              <Input
                type="password"
                value={password}
                onChange={(_, d) => setPassword(d.value)}
                autoComplete="new-password"
              />
            </Field>
            <Field label="Confirmar nueva contraseña *">
              <Input
                type="password"
                value={confirmPassword}
                onChange={(_, d) => setConfirmPassword(d.value)}
                autoComplete="new-password"
              />
            </Field>
            <Button type="submit" appearance="primary" disabled={loading} icon={<KeyResetRegular />}>
              {loading ? 'Validando…' : 'Restablecer contraseña'}
            </Button>
            <Button
              type="button"
              appearance="subtle"
              size="small"
              onClick={() => {
                setError(null);
                setMode('login');
              }}
            >
              Volver a iniciar sesión
            </Button>
          </form>
        )}

        {mode === 'force_change' && (
          <form className={styles.form} onSubmit={handleForceChange}>
            <MessageBar intent="warning" layout="multiline">
              <MessageBarBody>
                <MessageBarTitle>Cambio obligatorio de contraseña</MessageBarTitle>
                Su cuenta ({username}) requiere definir una contraseña personal antes de acceder.
              </MessageBarBody>
            </MessageBar>
            {needsCurrentPasswordInput && (
              <Field label="Contraseña actual o temporal *">
                <Input
                  type="password"
                  value={password}
                  onChange={(_, d) => setPassword(d.value)}
                  autoComplete="current-password"
                />
              </Field>
            )}
            <Field label="Nueva contraseña (mín. 8 caracteres) *">
              <Input
                type="password"
                value={recoveryInput}
                onChange={(_, d) => setRecoveryInput(d.value)}
                autoComplete="new-password"
              />
            </Field>
            <Field label="Confirmar nueva contraseña *">
              <Input
                type="password"
                value={confirmPassword}
                onChange={(_, d) => setConfirmPassword(d.value)}
                autoComplete="new-password"
              />
            </Field>
            <Button type="submit" appearance="primary" disabled={loading} icon={<ShieldLockRegular />}>
              {loading ? 'Guardando…' : 'Actualizar contraseña y continuar'}
            </Button>
            <Button
              type="button"
              appearance="subtle"
              size="small"
              icon={<SignOutRegular />}
              onClick={() => {
                setPendingSession(null);
                setPassword('');
                setRecoveryInput('');
                setConfirmPassword('');
                setError(null);
                setMode('login');
                onLogout?.();
              }}
            >
              Cerrar sesión
            </Button>
          </form>
        )}

        {mode === 'show_recovery_once' && oneTimeRecoveryCode && (
          <div className={styles.recoveryBox}>
            <Text weight="semibold" size={400}>
              Código de recuperación (se muestra una sola vez)
            </Text>
            <Text size={200} style={{ color: tokens.colorNeutralForeground2 }}>
              Guarde este código en un lugar seguro. Se almacena únicamente como hash Argon2id y permite recuperar acceso sin servidor de correo.
            </Text>
            <div style={{ display: 'flex', gap: '8px', alignItems: 'center' }}>
              <Input
                readOnly
                className="mono-num"
                value={oneTimeRecoveryCode}
                style={{ flex: 1, fontWeight: 600 }}
              />
              <Button
                appearance="outline"
                icon={copiedCode ? <CheckmarkCircleRegular /> : <CopyRegular />}
                onClick={copyRecovery}
              >
                {copiedCode ? 'Copiado' : 'Copiar'}
              </Button>
            </div>
            <Button
              appearance="primary"
              onClick={() => {
                if (pendingSession) {
                  onAuthenticated(pendingSession);
                } else {
                  setOneTimeRecoveryCode(null);
                  setMode('login');
                }
              }}
            >
              {pendingSession ? 'Entrar al sistema' : 'Ir a iniciar sesión'}
            </Button>
          </div>
        )}

        {!IS_TAURI_RUNTIME && mode === 'login' && (
          <>
            <Divider>Vista previa ficticia</Divider>
            <div className={styles.previewRow}>
              <div className={styles.previewButtons}>
                <Button
                  appearance="outline"
                  disabled={loading}
                  onClick={() => handlePreviewEnter('admin', true)}
                >
                  Admin ficticio
                </Button>
                <Button
                  appearance="outline"
                  disabled={loading}
                  onClick={() => handlePreviewEnter('reader', true)}
                >
                  Lector ficticio
                </Button>
              </div>
              <Button
                appearance="subtle"
                size="small"
                icon={<SignOutRegular />}
                disabled={loading}
                onClick={() => handlePreviewEnter('reader', false)}
              >
                Lector sin permiso de exportación
              </Button>
            </div>
          </>
        )}

        <div className={styles.metaFooter}>
          <span>v{APP_VERSION} · {APP_BUILD}</span>
          <span>SQLite local · Argon2id</span>
        </div>
      </Card>
    </div>
  );
}
