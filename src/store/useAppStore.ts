import { create } from 'zustand';
import { persist } from 'zustand/middleware';
import type { AccentPreset, ThemeMode } from '../theme/fluentTheme';
import type { SessionInfo, UserAccount } from '../api/types';

export const IS_TAURI_WEBVIEW =
  typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

export type NavRoute =
  | 'dashboard'
  | 'plantilla'
  | 'comparativo'
  | 'auditoria'
  | 'meses'
  | 'administracion';

export type CargoDisplayMode = 'column' | 'under-name' | 'hidden';
export type ColumnAlign = 'left' | 'center' | 'right';

export interface TablePreferences {
  hiddenColumns: string[];
  columnWidths: Record<string, number>;
  columnAligns: Record<string, ColumnAlign>;
  groupBy: string; // 'estamento' | 'categoria' | 'grupo' | 'cargo' | 'vinculo' | 'none'
  cargoMode: CargoDisplayMode;
}

export interface BannerNotice {
  id: string;
  intent: 'info' | 'warning' | 'success' | 'error';
  title: string;
  body: string;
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

const DEFAULT_TABLE_PREFS: TablePreferences = {
  hiddenColumns: [],
  columnWidths: {},
  columnAligns: {},
  groupBy: 'estamento',
  cargoMode: 'column',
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
        set((s) => ({
          tablePrefs: {
            ...s.tablePrefs,
            [tableId]: {
              ...(s.tablePrefs[tableId] ?? DEFAULT_TABLE_PREFS),
              ...patch,
            },
          },
        })),

      banners: IS_TAURI_WEBVIEW
        ? []
        : [
            {
              id: 'preview-mode-banner',
              intent: 'info',
              title: 'Entorno de vista previa web',
              body: 'Los datos mostrados son 100% ficticios. En la aplicación Windows (Tauri 2), los registros residen en SQLite (%LOCALAPPDATA%) gestionados por el núcleo Rust.',
            },
          ],
      dismissBanner: (id) => set((s) => ({ banners: s.banners.filter((b) => b.id !== id) })),
      pushBanner: (notice) =>
        set((s) => ({
          banners: [{ ...notice, id: makeBannerId() }, ...s.banners.slice(0, 3)],
        })),
    }),
    {
      name: 'rh_salud_ui_prefs_v1',
      partialize: (state) => ({
        themeMode: state.themeMode,
        accentPreset: state.accentPreset,
        reduceTransparency: state.reduceTransparency,
        sidebarCollapsed: state.sidebarCollapsed,
        tablePrefs: state.tablePrefs,
        activeMonthId: state.activeMonthId,
        dashboardMonthId: state.dashboardMonthId,
      }),
    }
  )
);
