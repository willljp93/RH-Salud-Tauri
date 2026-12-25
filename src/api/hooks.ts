import { useQuery, useMutation, useQueryClient } from '@tanstack/react-query';
import { dataAdapter } from './adapter';
import type {
  AuditStatus,
  CatalogItem,
  DashboardWidget,
  SalaryScale,
  SchemaColumn,
  UserAccount,
  WorkerRecord,
} from './types';

export const qk = {
  months: ['months'] as const,
  workers: (monthId: string) => ['workers', monthId] as const,
  schema: ['schema'] as const,
  catalogs: ['catalogs'] as const,
  scales: ['scales'] as const,
  audit: (monthId?: string) => ['audit', monthId ?? 'all'] as const,
  dashboard: ['dashboard-widgets'] as const,
  users: ['users'] as const,
  compare: (baseId: string, targetId: string) => ['compare', baseId, targetId] as const,
  backups: ['backups'] as const,
};

export function useMonthsQuery() {
  return useQuery({ queryKey: qk.months, queryFn: () => dataAdapter.listMonths() });
}

export function useWorkersQuery(monthId: string) {
  return useQuery({
    queryKey: qk.workers(monthId),
    queryFn: () => dataAdapter.listWorkers(monthId),
    enabled: Boolean(monthId),
  });
}

export function useSchemaQuery() {
  return useQuery({ queryKey: qk.schema, queryFn: () => dataAdapter.getSchema() });
}

export function useCatalogsQuery() {
  return useQuery({ queryKey: qk.catalogs, queryFn: () => dataAdapter.getCatalogs() });
}

export function useSalaryScalesQuery() {
  return useQuery({ queryKey: qk.scales, queryFn: () => dataAdapter.getSalaryScales() });
}

export function useAuditQuery(monthId?: string) {
  return useQuery({
    queryKey: qk.audit(monthId),
    queryFn: () => dataAdapter.getAuditItems(monthId),
  });
}

export function useDashboardWidgetsQuery() {
  return useQuery({ queryKey: qk.dashboard, queryFn: () => dataAdapter.getDashboardWidgets() });
}

export function useUsersQuery() {
  return useQuery({ queryKey: qk.users, queryFn: () => dataAdapter.getUsers() });
}

export function useComparisonQuery(baseMonthId: string, targetMonthId: string) {
  return useQuery({
    queryKey: qk.compare(baseMonthId, targetMonthId),
    queryFn: () => dataAdapter.compareMonths(baseMonthId, targetMonthId),
    enabled: Boolean(baseMonthId && targetMonthId),
  });
}

export function useBackupsQuery() {
  return useQuery({ queryKey: qk.backups, queryFn: () => dataAdapter.listBackups() });
}

export function useSaveWorkerMutation(monthId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (worker: WorkerRecord) => dataAdapter.saveWorker(worker),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.workers(monthId) });
      qc.invalidateQueries({ queryKey: ['compare'] });
      qc.invalidateQueries({ queryKey: ['audit'] });
    },
  });
}

export function useDeleteWorkersMutation(monthId: string) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (ids: string[]) => dataAdapter.deleteWorkers(monthId, ids),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.workers(monthId) });
      qc.invalidateQueries({ queryKey: ['audit'] });
      qc.invalidateQueries({ queryKey: ['compare'] });
    },
  });
}

export function useSaveSchemaMutation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (col: SchemaColumn) => dataAdapter.saveSchemaColumn(col),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: qk.schema });
      qc.invalidateQueries({ queryKey: ['workers'] });
    },
  });
}

export function useSaveCatalogMutation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (item: CatalogItem) => dataAdapter.saveCatalogItem(item),
    onSuccess: () => qc.invalidateQueries({ queryKey: qk.catalogs }),
  });
}

export function useSaveScaleMutation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (scale: SalaryScale) => dataAdapter.saveSalaryScale(scale),
    onSuccess: () => qc.invalidateQueries({ queryKey: qk.scales }),
  });
}

export function useAuditActionMutation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: ({ ids, status }: { ids: string[]; status: AuditStatus }) =>
      dataAdapter.updateAuditStatus(ids, status),
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ['audit'] });
      qc.invalidateQueries({ queryKey: ['workers'] });
    },
  });
}

export function useSaveDashboardMutation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (widgets: DashboardWidget[]) => dataAdapter.saveDashboardWidgets(widgets),
    onSuccess: () => qc.invalidateQueries({ queryKey: qk.dashboard }),
  });
}

export function useSaveUserMutation() {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: (user: UserAccount) => dataAdapter.saveUser(user),
    onSuccess: () => qc.invalidateQueries({ queryKey: qk.users }),
  });
}
