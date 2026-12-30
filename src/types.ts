export type NetworkMode = 'lan' | 'global';
export interface Settings {
  port: number;
  interfaceIp: string | null;
  mode: NetworkMode;
  pin: string;
  autoStop: boolean;
  expiresMinutes: number | null;
  bandwidthMbps: number | null;
  minimizeToTray: boolean;
  notifications: boolean;
  sound: boolean;
  clipboardWatch: boolean;
}
export interface SharedItem {
  id: string;
  name: string;
  sourcePath: string;
  size: number;
  isDirectory: boolean;
  fileCount: number;
  mime: string;
  deleteAfter: boolean;
  addedAt: number;
}
export interface Transfer {
  id: string;
  name: string;
  device: string;
  ip: string;
  preview: boolean;
  total: number | null;
  bytes: number;
  status: 'active' | 'completed' | 'cancelled' | 'failed';
  startedAt: number;
  speedBps: number;
  etaSeconds: number | null;
  requiresConfirmation: boolean;
  confirmed: boolean;
  note: string | null;
}
export interface LibraryFolder {
  id: string;
  name: string;
  path: string;
  available: boolean;
  saved: boolean;
  movies: number;
  size: number;
}
export interface Snapshot {
  settings: Settings;
  server: {
    online: boolean;
    port: number;
    url: string | null;
    pin: string;
    tunnelStatus: string;
    lastError: string | null;
  };
  items: SharedItem[];
  library: { roots: LibraryFolder[]; scanning: boolean };
  interfaces: { name: string; ip: string }[];
  peers: { id: string; ip: string; device: string; activeTransfers: number }[];
  transfers: Transfer[];
  totalBytes: number;
  bandwidthBps: number;
  uptimeSeconds: number;
}
export type AppEvent =
  | { type: 'transferCompleted'; name: string; device: string }
  | { type: 'clipboardPaths'; paths: string[] }
  | { type: 'notice'; message: string };
export type Page = 'dashboard' | 'movies' | 'files' | 'transfers' | 'settings';
