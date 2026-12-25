import { useState } from 'react';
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
  KeyRegular,
  PersonRegular,
  ShieldLockRegular,
  SignOutRegular,
} from '@fluentui/react-icons';
import { AppIcon } from './AppIcon';
import { dataAdapter, IS_TAURI_RUNTIME } from '../api/adapter';
import { APP_BUILD, APP_VERSION, type UserAccount } from '../api/types';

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
    maxWidth: '460px',
    padding: '28px',
    display: 'flex',
    flexDirection: 'column',
    gap: '18px',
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
  metaFooter: {
    display: 'flex',
    justifyContent: 'space-between',
    fontSize: '12px',
    color: tokens.colorNeutralForeground3,
    paddingTop: '4px',
  },
});

interface AuthGateProps {
  onAuthenticated: (user: UserAccount) => void;
}

export function AuthGate({ onAuthenticated }: AuthGateProps) {
  const styles = useStyles();
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    if (!username.trim() || !password) {
      setError('Ingrese usuario y contraseña.');
      return;
    }
    setLoading(true);
    try {
      if (IS_TAURI_RUNTIME) {
        const { invoke } = await import('@tauri-apps/api/core');
        const user = await invoke<UserAccount>('cmd_login', { username, password });
        onAuthenticated(user);
      } else {
        setError(
          'En la vista previa web no se prellenan ni validan contraseñas reales. Use los botones de acceso ficticio de vista previa.'
        );
      }
    } catch (err) {
      setError(err instanceof Error ? err.message : 'No se pudo iniciar sesión.');
    } finally {
      setLoading(false);
    }
  };

  const handlePreviewEnter = async (role: 'admin' | 'reader', canExport = true) => {
    setError(null);
    setLoading(true);
    try {
      const user = await dataAdapter.previewLoginByRole(role, canExport);
      onAuthenticated(user);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Error al iniciar vista previa.');
    } finally {
      setLoading(false);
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

        <form className={styles.form} onSubmit={handleSubmit}>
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
        </form>

        {!IS_TAURI_RUNTIME && (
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
