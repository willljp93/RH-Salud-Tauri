import { create } from 'zustand';
import { persist } from 'zustand/middleware';
import type { AccentPreset, ThemeMode } from '../theme/fluentTheme';
import type { IndicatorDisplayMode, IndicatorKey, SessionInfo, UserAccount } from '../api/types';

export const IS_TAURI_WEBVIEW =
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export type NavRoute =
  | 'dashboard'
  | 'plantilla'
  | 'comparativo'
  | 'auditoria'
  | 'meses'
  | 'administracion'
  | 'settings';

export type CargoDisplayMode = 'column' | 'under-name' | 'hidden';
export type ColumnAlign = 'left' | 'center' | 'right';
export type DashboardColorPreset = 'accent' | 'clinical' | 'ocean' | 'contrast';

export const INDICATOR_META: Array<{
  key: IndicatorKey;
  label: string;
  shortLabel: string;
  description: string;
  defaultMode: IndicatorDisplayMode;
}> = [
  { key: 'cuadro', label: 'Cuadro (Dirigente)', shortLabel: 'Cuadro', description: 'Personal dirigente marcado como Cuadro', defaultMode: 'tag' },
  { key: 'mision', label: 'Misión', shortLabel: 'Misión', description: 'Colaboración externa / Misión', defaultMode: 'tag' },
  { key: 'pluriempleo', label: 'Pluriempleo', shortLabel: 'Pluriempleo', description: 'Segunda plaza activa en la institución', defaultMode: 'tag' },
  { key: 'certificado_medico', label: 'Certificado médico', shortLabel: 'Cert. médico', description: 'Trabajador con certificado médico vigente', defaultMode: 'tag' },
  { key: 'licencia_maternidad', label: 'Licencia de maternidad', shortLabel: 'Maternidad', description: 'Trabajadora en licencia de maternidad', defaultMode: 'tag' },
  { key: 'contrato_determinado', label: 'Contrato Determinado', shortLabel: 'Contrato Det.', description: 'Vínculo laboral temporal o determinado', defaultMode: 'tag' },
  { key: 'vacante', label: 'Vacante', shortLabel: 'Vacante', description: 'Plaza aprobada sin persona ocupándola', defaultMode: 'tag' },
  { key: 'sin_ci', label: 'Sin CI', shortLabel: 'Sin CI', description: 'Persona en plaza cubierta pendiente de Carnet', defaultMode: 'tag' },
  { key: 'auditoria', label: 'Hallazgo de auditoría', shortLabel: 'Auditoría', description: 'Fila con advertencia o descuadre abierto', defaultMode: 'tag' },
];

export const DEFAULT_INDICATOR_DISPLAY: Record<IndicatorKey, IndicatorDisplayMode> = {
  cuadro: 'tag',
  mision: 'tag',
  pluriempleo: 'tag',
  certificado_medico: 'tag',
  licencia_maternidad: 'tag',
  contrato_determinado: 'tag',
  vacante: 'tag',
  sin_ci: 'tag',
  auditoria: 'tag',
};

export interface TablePreferences {
  hiddenColumns: string[];
  columnWidths: Record<string, number>;
  columnAligns: Record<string, ColumnAlign>;
  groupBy: string; // 'estamento' | 'estamento_con_cuadros' | 'categoria' | 'grupo' | 'cargo' | 'vinculo' | 'none'
  cargoMode: CargoDisplayMode;
  showVacantes: boolean;
  groupCuadrosAsArea: boolean;
  indicatorDisplay: Record<IndicatorKey, IndicatorDisplayMode>;
}

export interface BannerNotice {
  id: string;
  intent: 'info' | 'warning' | 'success' | 'error';
  title: string;
  body: string;
  persistent?: boolean;
}

interface AppStoreState {
  sessionUser: UserAccount | null;
  sessionToken: string | null;
  sessionExpiresAt: string | null;
  setSessionUser: (user: UserAccount | null) => void;
  setSession: (session: SessionInfo | null) => void;

  themeMode: ThemeMode;
  setThemeMode: (mode: ThemeMode) => void;
  accentPreset: AccentPreset;
  setAccentPreset: (accent: AccentPreset) => void;
  reduceTransparency: boolean;
  setReduceTransparency: (val: boolean) => void;
  zebraRows: boolean;
  setZebraRows: (val: boolean) => void;
  notificationTimeoutMs: number;
  setNotificationTimeoutMs: (ms: number) => void;
  dashboardColorPreset: DashboardColorPreset;
  setDashboardColorPreset: (preset: DashboardColorPreset) => void;

  activeRoute: NavRoute;
  setActiveRoute: (route: NavRoute) => void;
  adminSection: string;
  setAdminSection: (section: string) => void;
  sidebarCollapsed: boolean;
  toggleSidebar: () => void;

  activeMonthId: string;
  setActiveMonthId: (id: string) => void;
  dashboardMonthId: string;
  setDashboardMonthId: (id: string) => void;

  plantillaQuickFilter: { key: string; value: string; label: string } | null;
  setPlantillaQuickFilter: (f: { key: string; value: string; label: string } | null) => void;

  tablePrefs: Record<string, TablePreferences>;
  updateTablePrefs: (tableId: string, patch: Partial<TablePreferences>) => void;

  banners: BannerNotice[];
  dismissBanner: (id: string) => void;
  pushBanner: (notice: Omit<BannerNotice, 'id'>) => void;
}

export const DEFAULT_TABLE_PREFS: TablePreferences = {
  hiddenColumns: [],
  columnWidths: {},
  columnAligns: {},
  groupBy: 'estamento',
  cargoMode: 'column',
  showVacantes: true,
  groupCuadrosAsArea: false,
  indicatorDisplay: { ...DEFAULT_INDICATOR_DISPLAY },
};

function makeBannerId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return `bn-${crypto.randomUUID()}`;
  }
  return `bn-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
}

export const useAppStore = create<AppStoreState>()(
  persist(
    (set) => ({
      sessionUser: null,
      sessionToken: null,
      sessionExpiresAt: null,
      setSessionUser: (user) =>
        set((s) => ({
          sessionUser: user,
          sessionToken: user ? s.sessionToken : null,
          sessionExpiresAt: user ? s.sessionExpiresAt : null,
        })),
      setSession: (session) =>
        set({
          sessionUser: session?.user ?? null,
          sessionToken: session?.token ?? null,
          sessionExpiresAt: session?.expiresAt ?? null,
        }),

      themeMode: 'system',
      setThemeMode: (themeMode) => set({ themeMode }),
      accentPreset: 'system',
      setAccentPreset: (accentPreset) => set({ accentPreset }),
      reduceTransparency: false,
      setReduceTransparency: (reduceTransparency) => set({ reduceTransparency }),
      zebraRows: true,
      setZebraRows: (zebraRows) => set({ zebraRows }),
      notificationTimeoutMs: 5000,
      setNotificationTimeoutMs: (notificationTimeoutMs) => set({ notificationTimeoutMs }),
      dashboardColorPreset: 'accent',
      setDashboardColorPreset: (dashboardColorPreset) => set({ dashboardColorPreset }),

      activeRoute: 'dashboard',
      setActiveRoute: (activeRoute) => set({ activeRoute }),
      adminSection: 'catalogos',
      setAdminSection: (adminSection) => set({ adminSection }),
      sidebarCollapsed: false,
      toggleSidebar: () => set((s) => ({ sidebarCollapsed: !s.sidebarCollapsed })),

      activeMonthId: IS_TAURI_WEBVIEW ? '' : 'm-2025-02',
      setActiveMonthId: (activeMonthId) => set({ activeMonthId }),
      dashboardMonthId: IS_TAURI_WEBVIEW ? '' : 'm-2025-02',
      setDashboardMonthId: (dashboardMonthId) => set({ dashboardMonthId }),

      plantillaQuickFilter: null,
      setPlantillaQuickFilter: (plantillaQuickFilter) => set({ plantillaQuickFilter }),

      tablePrefs: {
        plantilla: { ...DEFAULT_TABLE_PREFS },
      },
      updateTablePrefs: (tableId, patch) =>
        set((s) => {
          const prev = s.tablePrefs[tableId] ?? DEFAULT_TABLE_PREFS;
          return {
            tablePrefs: {
              ...s.tablePrefs,
              [tableId]: {
                ...DEFAULT_TABLE_PREFS,
                ...prev,
                ...patch,
                indicatorDisplay: {
                  ...DEFAULT_INDICATOR_DISPLAY,
                  ...(prev.indicatorDisplay ?? {}),
                  ...(patch.indicatorDisplay ?? {}),
                },
              },
            },
          };
        }),

      banners: IS_TAURI_WEBVIEW
        ? []
        : [
            {
              id: 'preview-mode-banner',
              intent: 'info',
              title: 'Entorno de vista previa web',
              body: 'Los datos mostrados son 100% ficticios. En la aplicación Windows (Tauri 2), los registros residen en SQLite (%LOCALAPPDATA%) gestionados por el núcleo Rust.',
              persistent: true,
            },
          ],
      dismissBanner: (id) => set((s) => ({ banners: s.banners.filter((b) => b.id !== id) })),
      pushBanner: (notice) =>
        set((s) => ({
          banners: [{ ...notice, id: makeBannerId() }, ...s.banners.slice(0, 3)],
        })),
    }),
    {
      name: 'rh_salud_ui_prefs_v2',
      partialize: (state) => ({
        themeMode: state.themeMode,
        accentPreset: state.accentPreset,
        reduceTransparency: state.reduceTransparency,
        zebraRows: state.zebraRows,
        notificationTimeoutMs: state.notificationTimeoutMs,
        dashboardColorPreset: state.dashboardColorPreset,
        sidebarCollapsed: state.sidebarCollapsed,
        tablePrefs: state.tablePrefs,
        activeMonthId: state.activeMonthId,
        dashboardMonthId: state.dashboardMonthId,
      }),
    }
  )
);
