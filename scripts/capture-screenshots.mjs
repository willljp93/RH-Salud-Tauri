import { spawn } from 'node:child_process';
import fs from 'node:fs';
import http from 'node:http';
import path from 'node:path';
import process from 'node:process';
import { chromium } from 'playwright';

const HOST = '127.0.0.1';
const PORT = Number(process.env.SCREENSHOT_PORT || 4173);
const BASE_URL = `http://${HOST}:${PORT}/`;
const OUT_ROOT = path.resolve(process.cwd(), 'artifacts', 'screenshots');
const DIST_DIR = path.resolve(process.cwd(), 'dist');

const THEMES = [
  { mode: 'dark', folder: 'dark', label: 'Oscuro' },
  { mode: 'light', folder: 'light', label: 'Claro' },
];

const VIEWPORT = { width: 1440, height: 900 };
const MIN_PNG_BYTES = 5_000;

function waitForServer(url, timeoutMs = 30_000) {
  const startedAt = Date.now();
  return new Promise((resolve, reject) => {
    const attempt = () => {
      const req = http.get(url, (res) => {
        res.resume();
        if (res.statusCode && res.statusCode >= 200 && res.statusCode < 500) {
          resolve();
          return;
        }
        retry();
      });
      req.on('error', retry);
      req.setTimeout(2_000, () => {
        req.destroy();
        retry();
      });
    };

    const retry = () => {
      if (Date.now() - startedAt > timeoutMs) {
        reject(new Error(`Tiempo de espera agotado esperando ${url}`));
        return;
      }
      setTimeout(attempt, 250);
    };

    attempt();
  });
}

function startPreviewServer() {
  if (!fs.existsSync(path.join(DIST_DIR, 'index.html'))) {
    throw new Error('No existe dist/index.html. Ejecute "npm run build" antes de "npm run screenshots".');
  }

  const viteBin = path.resolve(process.cwd(), 'node_modules', 'vite', 'bin', 'vite.js');
  const child = spawn(
    process.execPath,
    [viteBin, 'preview', '--host', HOST, '--port', String(PORT), '--strictPort'],
    {
      stdio: ['ignore', 'pipe', 'pipe'],
      env: { ...process.env, NODE_ENV: 'production' },
    }
  );

  let stderr = '';
  child.stderr.on('data', (chunk) => {
    stderr += chunk.toString();
  });

  return {
    child,
    getStderr: () => stderr.trim(),
    stop: async () => {
      if (child.exitCode !== null || child.killed) return;
      child.kill('SIGTERM');
      await new Promise((resolve) => {
        const timer = setTimeout(() => {
          if (child.exitCode === null) child.kill('SIGKILL');
          resolve();
        }, 4_000);
        child.once('exit', () => {
          clearTimeout(timer);
          resolve();
        });
      });
    },
  };
}

function buildInitialUiPrefs(mode) {
  const defaultTablePrefs = {
    hiddenColumns: null,
    columnWidths: {},
    columnAligns: {},
    groupBy: 'estamento',
    cargoMode: 'column',
    showVacantes: true,
    groupCuadrosAsArea: false,
    indicatorDisplay: {
      cuadro: 'tag',
      mision: 'tag',
      pluriempleo: 'tag',
      certificado_medico: 'tag',
      licencia_maternidad: 'tag',
      contrato_determinado: 'tag',
      vacante: 'tag',
      sin_ci: 'tag',
      auditoria: 'tag',
    },
  };

  const userVisual = {
    themeMode: mode,
    accentPreset: 'system',
    reduceTransparency: false,
    zebraRows: true,
    notificationTimeoutMs: 5000,
    dashboardColorPreset: 'accent',
    sidebarCollapsed: false,
    tablePrefs: { plantilla: defaultTablePrefs },
  };

  return {
    state: {
      ...userVisual,
      visualPrefsByUser: {
        guest: userVisual,
        'u-admin-preview': userVisual,
      },
      activeMonthId: 'm-2025-02',
      dashboardMonthId: 'm-2025-02',
    },
    version: 3,
  };
}

async function waitForUiSettle(page, extraMs = 450) {
  await page.waitForLoadState('networkidle').catch(() => {});
  await page.evaluate(() => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r))));
  if (extraMs > 0) await page.waitForTimeout(extraMs);
}

async function dismissOpenDialogs(page) {
  const dialog = page.getByRole('dialog');
  if ((await dialog.count()) > 0) {
    await page.keyboard.press('Escape');
    await page.waitForTimeout(250);
  }
}

async function saveShot(page, folder, filename, results) {
  const targetDir = path.join(OUT_ROOT, folder);
  fs.mkdirSync(targetDir, { recursive: true });
  const targetPath = path.join(targetDir, filename);

  await waitForUiSettle(page, 450);
  await page.screenshot({ path: targetPath, fullPage: false, animations: 'disabled' });

  const stat = fs.statSync(targetPath);
  if (stat.size < MIN_PNG_BYTES) {
    throw new Error(`Captura sospechosamente pequeña (${stat.size} bytes): ${targetPath}`);
  }
  results.push({ file: path.relative(process.cwd(), targetPath), bytes: stat.size });
}

async function captureTheme(browser, theme, results) {
  const context = await browser.newContext({
    viewport: VIEWPORT,
    deviceScaleFactor: 1,
    colorScheme: theme.mode,
    locale: 'es-ES',
  });

  const pageErrors = [];
  const consoleErrors = [];

  try {
    const page = await context.newPage();
    page.setDefaultTimeout(15_000);

    await page.addInitScript(
      ({ prefs }) => {
        try {
          window.localStorage.setItem('rh_salud_ui_prefs_v2', JSON.stringify(prefs));
        } catch {
          // Entorno sin almacenamiento disponible
        }
      },
      { prefs: buildInitialUiPrefs(theme.mode) }
    );

    page.on('pageerror', (err) => {
      pageErrors.push(err.message || String(err));
    });
    page.on('console', (msg) => {
      if (msg.type() === 'error') {
        const text = msg.text();
        // Ignorar avisos esperados si el navegador no tiene recursos externos o favicon
        if (text.includes('favicon.ico') || text.includes('ERR_CONNECTION_REFUSED')) return;
        consoleErrors.push(text);
      }
    });

    await page.goto(BASE_URL, { waitUntil: 'networkidle' });
    await page.getByText('Seleccione su cuenta de la aplicación para continuar:').waitFor();

    // 2. Login estilo Windows (tarjetas con avatares circulares)
    await saveShot(page, theme.folder, '02-login-windows.png', results);

    // 1. Login manual (usuario y contraseña)
    await page.getByRole('button', { name: 'Usar otro usuario manualmente' }).click();
    await page.getByRole('button', { name: 'Iniciar sesión' }).waitFor();
    await saveShot(page, theme.folder, '01-login.png', results);

    // Iniciar sesión en vista previa web con cuenta administradora ficticia
    await page.getByRole('button', { name: 'Admin ficticio', exact: true }).click();
    await page.getByRole('button', { name: 'Dashboard', exact: true }).waitFor();
    await page.getByText('Nómina total').waitFor();

    // 3. Dashboard (KPIs + gráficos ECharts)
    await page.waitForTimeout(800);
    await saveShot(page, theme.folder, '03-dashboard.png', results);

    // 4. Plantilla agrupada con tags
    await page.getByRole('button', { name: 'Plantilla / Nómina', exact: true }).click();
    await page.getByText('Plantilla y Nómina').waitFor();
    await page.getByText('Médicos').first().waitFor();
    await page.waitForTimeout(500);
    await saveShot(page, theme.folder, '04-plantilla-agrupada-tags.png', results);

    // 5. Nómina (vista plana sin agrupar)
    const groupDropdown = page.getByRole('combobox', { name: 'Agrupar por' });
    await groupDropdown.click();
    await page.getByRole('option', { name: 'Sin agrupar', exact: true }).click();
    await page.waitForTimeout(450);
    await saveShot(page, theme.folder, '05-nomina.png', results);

    // Restaurar agrupación por Área para no afectar estado si se reutiliza
    await groupDropdown.click();
    await page.getByRole('option', { name: 'Agrupar: Área', exact: true }).click();

    // 6. Importador Excel (asistente de 5 pasos con análisis ficticio)
    await page.getByRole('button', { name: 'Administración', exact: true }).click();
    await page.getByText('Configuración exclusiva de Administrador').first().waitFor();
    await page.getByRole('button', { name: 'Importar / Exportar', exact: true }).click();
    await page.getByRole('button', { name: 'Abrir Asistente de Importación Excel', exact: true }).click();
    await page.getByRole('dialog').waitFor();
    await page.getByText('FEBRERO_2025_DEMO.xlsx').waitFor();
    await page.waitForTimeout(450);
    await saveShot(page, theme.folder, '06-importador-excel.png', results);
    await dismissOpenDialogs(page);

    // 7. Auditoría
    await page.getByRole('button', { name: 'Auditoría', exact: true }).click();
    await page.getByText('Control de cuadre contra columna Z').waitFor();
    await page.waitForTimeout(400);
    await saveShot(page, theme.folder, '07-auditoria.png', results);

    // 8. Comparativo
    await page.getByRole('button', { name: 'Comparativo', exact: true }).click();
    await page.getByText('Comparativo mensual').waitFor();
    await page.waitForTimeout(450);
    await saveShot(page, theme.folder, '08-comparativo.png', results);

    // 9. Administración / Catálogos
    await page.getByRole('button', { name: 'Administración', exact: true }).click();
    await page.getByRole('button', { name: 'Catálogos', exact: true }).click();
    await page.getByText(/Plazas aprobadas por Área y Cargo/i).waitFor();
    await page.waitForTimeout(450);
    await saveShot(page, theme.folder, '09-administracion-catalogos.png', results);

    // 10. Ajustes
    await page.getByRole('button', { name: 'Ajustes', exact: true }).click();
    await page.getByText('Apariencia y notificaciones').waitFor();
    await page.getByText('Vista previa en vivo').waitFor();
    await page.waitForTimeout(450);
    await saveShot(page, theme.folder, '10-ajustes.png', results);

    if (pageErrors.length > 0) {
      throw new Error(`Errores de página en tema ${theme.label}: ${pageErrors.join(' | ')}`);
    }
    if (consoleErrors.length > 0) {
      throw new Error(`Errores de consola en tema ${theme.label}: ${consoleErrors.join(' | ')}`);
    }
  } finally {
    await context.close();
  }
}

async function main() {
  fs.rmSync(OUT_ROOT, { recursive: true, force: true });
  fs.mkdirSync(OUT_ROOT, { recursive: true });

  const server = startPreviewServer();
  let browser;
  const results = [];

  try {
    await waitForServer(BASE_URL);
    const launchOpts = { headless: true };
    if (process.env.CHROMIUM_EXECUTABLE_PATH) {
      launchOpts.executablePath = process.env.CHROMIUM_EXECUTABLE_PATH;
    }
    browser = await chromium.launch(launchOpts);

    for (const theme of THEMES) {
      console.log(`Capturando interfaz en tema ${theme.label} (${theme.mode})...`);
      await captureTheme(browser, theme, results);
    }

    console.log(`\nCapturas completadas (${results.length} archivos PNG):`);
    for (const r of results) {
      console.log(` - ${r.file} (${(r.bytes / 1024).toFixed(1)} KB)`);
    }
  } catch (err) {
    const serverStderr = server.getStderr();
    if (serverStderr) {
      console.error('Salida stderr de vite preview:', serverStderr);
    }
    throw err;
  } finally {
    if (browser) await browser.close();
    await server.stop();
  }
}

main().catch((err) => {
  console.error('Error capturando pantallas:', err);
  process.exit(1);
});
