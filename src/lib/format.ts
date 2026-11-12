export function formatBytes(bytes: number, decimals = 1): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B';
  const units = ['B', 'KB', 'MB', 'GB', 'TB', 'PB'];
  const power = Math.min(Math.floor(Math.log(bytes) / Math.log(1000)), units.length - 1);
  return `${(bytes / 1000 ** power).toFixed(power === 0 ? 0 : decimals)} ${units[power]}`;
}
export function formatUptime(seconds: number): string {
  const h = Math.floor(seconds / 3600),
    m = Math.floor((seconds % 3600) / 60),
    s = Math.floor(seconds % 60);
  return h > 0
    ? `${h}h ${String(m).padStart(2, '0')}m`
    : `${String(m).padStart(2, '0')}m ${String(s).padStart(2, '0')}s`;
}
export function formatEta(seconds: number | null): string {
  if (seconds == null) return 'Estimating…';
  if (seconds < 60) return `${seconds}s left`;
  if (seconds < 3600) return `${Math.ceil(seconds / 60)}m left`;
  return `${Math.floor(seconds / 3600)}h ${Math.ceil((seconds % 3600) / 60)}m left`;
}
export function pathsFromText(text: string): string[] {
  return [
    ...new Set(
      text
        .split(/\r?\n/)
        .map((path) => path.trim().replace(/^"(.*)"$/, '$1'))
        .filter(Boolean),
    ),
  ];
}
export function shareUrl(base: string, itemId?: string, pin?: string): string {
  const url = new URL(base);
  if (itemId) url.searchParams.set('file', itemId);
  if (pin != null) url.hash = new URLSearchParams({ pin }).toString();
  return url.toString().replace(/\/$/, '');
}
