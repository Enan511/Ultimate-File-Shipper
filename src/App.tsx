import { useCallback, useEffect, useRef, useState } from 'react';
import { AnimatePresence, motion, MotionConfig, useReducedMotion } from 'framer-motion';
import { QRCodeSVG } from 'qrcode.react';
import {
  Activity,
  ArrowRight,
  ArrowUpRight,
  Check,
  ChevronRight,
  Clock3,
  Copy,
  FilePlus2,
  Files,
  Film,
  FolderPlus,
  Gauge,
  HelpCircle,
  KeyRound,
  LayoutDashboard,
  Link2,
  Network,
  Plus,
  Power,
  QrCode,
  Settings2,
  ShieldCheck,
  Smartphone,
  Upload,
  Users,
} from 'lucide-react';
import { command, copyText, desktop, enableAudio, chime, initialSnapshot } from './lib/bridge';
import { formatBytes, formatUptime, pathsFromText, shareUrl } from './lib/format';
import type { AppEvent, Page, Settings, SharedItem, Snapshot } from './types';
import { Modal, Toasts } from './components/ui';
import type { Toast } from './components/ui';
import BandwidthChart from './components/BandwidthChart';
import MoviesView from './components/MoviesView';
import FilesTable from './components/FilesTable';
import SettingsView from './components/SettingsView';
import TransfersView from './components/TransfersView';
import ServerPanel from './components/ServerPanel';
import { RollingText, spring, Swap } from './components/motion';

const navigation = [
  { id: 'dashboard' as Page, label: 'Dashboard', icon: LayoutDashboard },
  { id: 'movies' as Page, label: 'Movies', icon: Film },
  { id: 'files' as Page, label: 'Shared files', icon: Files },
  { id: 'transfers' as Page, label: 'Active transfers', icon: Activity },
  { id: 'settings' as Page, label: 'Settings', icon: Settings2 },
];

export default function App() {
  const [snapshot, setSnapshot] = useState<Snapshot>(initialSnapshot);
  const latest = useRef(snapshot);
  latest.current = snapshot;
  const [page, setPage] = useState<Page>('dashboard');
  const [busy, setBusy] = useState<string | null>(null);
  const [toasts, setToasts] = useState<Toast[]>([]);
  const [adding, setAdding] = useState(false),
    [pathText, setPathText] = useState('');
  const [sharing, setSharing] = useState<{ item?: SharedItem } | null>(null);
  const [deleting, setDeleting] = useState<SharedItem | null>(null),
    [deleteText, setDeleteText] = useState('');
  const [dragging, setDragging] = useState(false),
    [help, setHelp] = useState(false);
  const [samples, setSamples] = useState<number[]>(Array(61).fill(0));
  const toastId = useRef(0);
  const reduced = useReducedMotion();
  const notify = useCallback((message: string, error = false, action?: Toast['action']) => {
    const id = ++toastId.current;
    setToasts((old) => [...old.slice(-1), { id, message, error, action }]);
    if (!action)
      window.setTimeout(
        () => setToasts((old) => old.filter((toast) => toast.id !== id)),
        error ? 10000 : 5000,
      );
  }, []);
  const run = useCallback(
    async (name: string, args?: Record<string, unknown>, success?: string) => {
      setBusy(name);
      try {
        const result = await command<Snapshot>(name, args);
        setSnapshot(result);
        if (success) notify(success);
        return true;
      } catch (error) {
        notify(String(error), true);
        return false;
      } finally {
        setBusy(null);
      }
    },
    [notify],
  );
  const addLibrary = useCallback(
    async (paths: string[]) => {
      const success = await run(
        'add_library_folders',
        { paths },
        'Movie folders updated. Every movie inside is ready to browse.',
      );
      if (success) {
        setAdding(false);
        setPage('movies');
      }
      return success;
    },
    [run],
  );
  const addPaths = useCallback(
    async (paths: string[]) => {
      if (!paths.length) return false;
      const success = await run(
        'add_paths',
        { paths },
        'Added to your sharing library. Originals stay in place.',
      );
      if (success) {
        setAdding(false);
        setPathText('');
      }
      return success;
    },
    [run],
  );
  const copy = useCallback(
    async (value: string, message = 'Link copied. Ready to send.') => {
      try {
        await copyText(value);
        notify(message);
      } catch (error) {
        notify(`Could not copy: ${String(error)}`, true);
      }
    },
    [notify],
  );
  const pick = useCallback(
    async (directory: boolean) => {
      if (!desktop) {
        notify('Launch the desktop app with npm run desktop to choose files and folders.', true);
        return;
      }
      try {
        const { open } = await import('@tauri-apps/plugin-dialog');
        const paths = await open({
          directory,
          multiple: true,
          title: directory ? 'Choose folders to share' : 'Choose files to share',
        });
        if (paths) await addPaths(Array.isArray(paths) ? paths : [paths]);
      } catch (error) {
        notify(String(error), true);
      }
    },
    [addPaths, notify],
  );

  const pickLibrary = useCallback(async () => {
    if (!desktop) {
      notify('Launch the desktop app with npm run desktop to choose movie folders.', true);
      return;
    }
    try {
      const { open } = await import('@tauri-apps/plugin-dialog');
      const paths = await open({ directory: true, multiple: true, title: 'Choose movie folders' });
      if (paths) await addLibrary(Array.isArray(paths) ? paths : [paths]);
    } catch (error) {
      notify(String(error), true);
    }
  }, [addLibrary, notify]);

  useEffect(() => {
    if (!desktop) return;
    let disposed = false;
    const off: (() => void)[] = [];
    const addOff = (dispose: () => void) => {
      if (disposed) dispose();
      else off.push(dispose);
    };
    void (async () => {
      const { listen } = await import('@tauri-apps/api/event');
      addOff(await listen<Snapshot>('ufs:snapshot', (event) => setSnapshot(event.payload)));
      addOff(
        await listen<AppEvent>('ufs:activity', (event) => {
          if (event.payload.type === 'transferCompleted') {
            notify(`Delivered ${event.payload.name} to ${event.payload.device}.`);
            if (latest.current.settings.sound) chime();
          } else if (event.payload.type === 'clipboardPaths') {
            const paths = event.payload.paths;
            notify(
              `${paths.length} copied path${paths.length === 1 ? '' : 's'} ready to share.`,
              false,
              {
                label: 'Add to share',
                onClick: () => {
                  void addPaths(paths);
                },
              },
            );
          } else notify(event.payload.message, true);
        }),
      );
      const { getCurrentWebview } = await import('@tauri-apps/api/webview');
      addOff(
        await getCurrentWebview().onDragDropEvent((event) => {
          if (event.payload.type === 'enter' || event.payload.type === 'over') setDragging(true);
          if (event.payload.type === 'leave') setDragging(false);
          if (event.payload.type === 'drop') {
            setDragging(false);
            void addPaths(event.payload.paths);
          }
        }),
      );
      const result = await command<Snapshot>('get_snapshot');
      if (!disposed) setSnapshot(result);
    })().catch((error) => notify(`Could not connect to UFS: ${String(error)}`, true));
    return () => {
      disposed = true;
      off.forEach((dispose) => dispose());
    };
  }, [addPaths, notify]);
  useEffect(() => {
    const timer = window.setInterval(
      () => setSamples((old) => [...old.slice(-60), latest.current.bandwidthBps]),
      1000,
    );
    return () => window.clearInterval(timer);
  }, []);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault();
        setAdding(true);
      }
    };
    const dragOver = (event: DragEvent) => {
      event.preventDefault();
    };
    const drop = (event: DragEvent) => {
      event.preventDefault();
      if (!desktop) notify('Native file drop is available in the UFS desktop app.', true);
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('dragover', dragOver);
    window.addEventListener('drop', drop);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('dragover', dragOver);
      window.removeEventListener('drop', drop);
    };
  }, [notify]);

  const { server, settings, items, library, transfers, peers } = snapshot;
  const movieCount = library.roots.reduce((sum, root) => sum + root.movies, 0);
  const active = transfers.filter((transfer) => transfer.status === 'active');
  const changeSettings = (patch: Partial<Settings>) =>
    run('update_settings', { settings: { ...settings, ...patch } });
  const startStop = () => {
    enableAudio();
    void run(
      server.online ? 'stop_server' : 'start_server',
      undefined,
      server.online
        ? 'Server stopped. Session access has been revoked.'
        : 'Your server is online. Let’s ship something.',
    );
  };
  const onDelete = (item: SharedItem) => {
    if (item.deleteAfter)
      void run(
        'set_delete_after',
        { id: item.id, enabled: false, confirmPath: null },
        'Original will be kept.',
      );
    else {
      setDeleting(item);
      setDeleteText('');
    }
  };
  const fileProps = {
    items,
    online: server.online && !!server.url,
    busy: !!busy,
    onAdd: () => setAdding(true),
    onPick: (directory: boolean) => {
      void pick(directory);
    },
    onRemove: (item: SharedItem) => {
      void run('remove_item', { id: item.id }, 'Removed from sharing. Original kept.');
    },
    onDelete,
    onShare: (item?: SharedItem) => setSharing({ item }),
    onCopy: (item: SharedItem) => {
      if (server.url) void copy(shareUrl(server.url, item.id));
    },
  };
  const pageMeta = {
    dashboard: {
      label: 'Overview',
      title: (
        <>
          Your files. <span>Anywhere.</span>
        </>
      ),
      text: 'Big ideas. Bigger files. Effortlessly delivered.',
    },
    movies: {
      label: 'Movies',
      title: (
        <>
          Your movies. <span>Any screen.</span>
        </>
      ),
      text: 'Choose folders once, then stream or download from any device.',
    },
    files: {
      label: 'Shared files',
      title: (
        <>
          Ready to <span>ship.</span>
        </>
      ),
      text: 'A home for everything you want to send.',
    },
    transfers: {
      label: 'Transfers',
      title: (
        <>
          Follow the <span>flow.</span>
        </>
      ),
      text: 'Every connection. Every byte. In real time.',
    },
    settings: {
      label: 'Settings',
      title: (
        <>
          Make yourself <span>at home.</span>
        </>
      ),
      text: 'Fine-tune the little things that make sharing yours.',
    },
  }[page];

  return (
    <MotionConfig reducedMotion="user">
      <div className="app-shell">
        <aside className="sidebar">
          <a
            className="brand"
            href="#"
            onClick={(event) => {
              event.preventDefault();
              setPage('dashboard');
            }}
            aria-label="Ultimate File Shipper home"
          >
            <img src="/brand.png" alt="" />
            <div>
              ultimate
              <span>
                file shipper<span className="brand-period">.</span>
              </span>
            </div>
          </a>
          <span className="nav-label">YOUR WORKSPACE</span>
          <nav>
            {navigation.map(({ id, label, icon: Icon }) => (
              <button
                key={id}
                className={`nav-item ${page === id ? 'selected' : ''}`}
                onClick={() => setPage(id)}
                aria-current={page === id ? 'page' : undefined}
                aria-label={label}
                title={label}
              >
                <Icon size={18} strokeWidth={1.7} />
                <span>{label}</span>
                {id === 'movies' && movieCount > 0 && (
                  <span className="nav-count" key={movieCount}>
                    {movieCount}
                  </span>
                )}
                {id === 'files' && items.length > 0 && (
                  <span className="nav-count" key={items.length}>
                    {items.length}
                  </span>
                )}
                {id === 'transfers' && active.length > 0 && (
                  <span className="nav-count mint" key={active.length}>
                    {active.length}
                  </span>
                )}
                {page === id && (
                  <motion.span className="nav-active" layoutId="nav-active" transition={spring} />
                )}
              </button>
            ))}
          </nav>
          <button className="quick-add" onClick={() => setAdding(true)}>
            <Plus size={16} />
            <span>Quick add</span>
            <kbd>⌃ K</kbd>
          </button>
          <div className="sidebar-bottom">
            <div className="sidebar-privacy">
              <ShieldCheck size={20} />
              <p>
                Your files stay
                <br />
                on your device.
              </p>
            </div>
            <button className="help-button" onClick={() => setHelp(true)}>
              <HelpCircle size={16} />
              <span>A little guidance</span>
              <ArrowUpRight size={13} />
            </button>
            <div className="sidebar-version">
              Ultimate File Shipper <span>v0.2.2</span>
            </div>
          </div>
        </aside>
        <div className="app-main">
          <header className="topbar">
            <div className="breadcrumbs">
              Workspace <ChevronRight size={12} />
              <strong>{pageMeta.label}</strong>
            </div>
            <div className="topbar-right">
              {!desktop && <span className="preview-badge">INTERFACE PREVIEW</span>}
              <span className={`connection-status ${server.online ? 'online' : ''}`}>
                <span className="status-dot" />
                {server.online
                  ? settings.mode === 'global'
                    ? server.tunnelStatus === 'connecting'
                      ? 'Opening internet tunnel…'
                      : 'Internet connected'
                    : 'Local network online'
                  : 'Ready to connect'}
              </span>
              <span className="topbar-divider" />
              <button
                className="icon-button"
                aria-label="Open settings"
                onClick={() => setPage('settings')}
              >
                <Settings2 size={17} />
              </button>
            </div>
          </header>
          <main className="main-content">
            <div className="page-heading">
              <div>
                <span className="eyebrow">
                  <span className="tiny-star">✳</span> A LITTLE CLOSER, EVERY DAY
                </span>
                <h1>{pageMeta.title}</h1>
                <p>{pageMeta.text}</p>
              </div>
              <div className="heading-right">
                <span>
                  {new Intl.DateTimeFormat('en-US', {
                    weekday: 'short',
                    month: 'short',
                    day: 'numeric',
                  }).format(new Date())}
                </span>
                {page === 'dashboard' && (
                  <button className="button" onClick={() => void pickLibrary()} disabled={!!busy}>
                    <Film size={16} /> Add movie folders
                  </button>
                )}
                {page === 'dashboard' && (
                  <button
                    className="button primary"
                    onClick={() => setAdding(true)}
                    disabled={!!busy}
                  >
                    <Plus size={16} /> Add files <span className="button-key">⌃ K</span>
                  </button>
                )}
              </div>
            </div>
            <AnimatePresence mode="wait">
              <motion.div
                key={page}
                initial={reduced ? false : { opacity: 0, y: 7 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0 }}
                transition={{ duration: 0.18 }}
              >
                {page === 'dashboard' && (
                  <>
                    <ServerPanel
                      snapshot={snapshot}
                      busy={busy}
                      onToggle={startStop}
                      onChange={changeSettings}
                      onShare={() => setSharing({})}
                      onSettings={() => setPage('settings')}
                    />
                    {server.lastError && (
                      <div className="server-error">
                        <span>{server.lastError}</span>
                        <button className="text-button" onClick={() => setPage('settings')}>
                          Review settings <ArrowRight size={13} />
                        </button>
                      </div>
                    )}
                    <div className="metrics-grid">
                      <Metric
                        label="Total data transferred"
                        value={formatBytes(snapshot.totalBytes)}
                        icon={ArrowUpRight}
                        tone="mint"
                        foot="From this workspace"
                        badge="ALL DELIVERIES"
                      />
                      <Metric
                        label="Active peers"
                        value={String(peers.length).padStart(2, '0')}
                        icon={Users}
                        tone="purple"
                        foot={peers.length ? 'Connected and ready' : 'Waiting for a connection'}
                        badge="LIVE CONNECTIONS"
                      />
                      <Metric
                        label="Current bandwidth"
                        value={`${(snapshot.bandwidthBps / 1e6).toFixed(1)} MB/s`}
                        icon={Gauge}
                        tone="blue"
                        foot={
                          settings.bandwidthMbps
                            ? `${settings.bandwidthMbps} MB/s cap per client`
                            : 'No speed limits. Just flow.'
                        }
                        badge="REAL TIME"
                      />
                      <Metric
                        label="Server uptime"
                        value={formatUptime(snapshot.uptimeSeconds)}
                        icon={Clock3}
                        tone="amber"
                        foot={
                          server.online ? 'Making every second count' : 'Your next session awaits'
                        }
                        badge="THIS SESSION"
                      />
                    </div>
                    <div className="dashboard-library">
                      <FilesTable
                        {...fileProps}
                        showAdd={false}
                        onViewAll={() => setPage('files')}
                      />
                    </div>
                    <div className="dashboard-grid">
                      <BandwidthChart
                        samples={samples}
                        online={server.online}
                        bandwidth={snapshot.bandwidthBps}
                        total={formatBytes(snapshot.totalBytes)}
                      />
                      <PeersPanel
                        peers={peers}
                        online={server.online}
                        onShare={() => setSharing({})}
                      />
                    </div>
                  </>
                )}
                {page === 'movies' && (
                  <MoviesView
                    library={library}
                    online={server.online && !!server.url}
                    busy={busy}
                    onPick={() => void pickLibrary()}
                    onKeep={(path) => void addLibrary([path])}
                    onRefresh={() => void run('scan_library', undefined, 'Movie list refreshed.')}
                    onRemove={(id) =>
                      void run(
                        'remove_library_folder',
                        { id },
                        'Folder removed from Movies. Your files are untouched.',
                      )
                    }
                    onToggle={startStop}
                    onShare={() => setSharing({})}
                  />
                )}
                {page === 'files' && (
                  <>
                    <div className="library-summary">
                      <span>
                        <Files size={15} /> {items.length} shared items
                      </span>
                      <span>
                        {formatBytes(items.reduce((sum, item) => sum + item.size, 0))} in original
                        locations
                      </span>
                      <span>
                        <ShieldCheck size={13} /> No staging folder. Ever.
                      </span>
                    </div>
                    <FilesTable {...fileProps} full />
                  </>
                )}
                {page === 'transfers' && (
                  <TransfersView
                    transfers={transfers}
                    busy={!!busy}
                    onCancel={(id) => {
                      void run('cancel_transfer', { id }, 'Transfer cancelled.');
                    }}
                  />
                )}
                {page === 'settings' && (
                  <SettingsView
                    snapshot={snapshot}
                    busy={!!busy}
                    onSave={(draft) =>
                      run(
                        'update_settings',
                        { settings: draft },
                        'Settings saved. Make yourself at home.',
                      )
                    }
                  />
                )}
              </motion.div>
            </AnimatePresence>
            <footer className="app-footer">
              <span>
                <ShieldCheck size={12} /> Your files stay right where they belong.
              </span>
              <span>
                Built for the way you share. <span className="footer-spark">✳</span>
              </span>
            </footer>
          </main>
        </div>
        {adding && (
          <Modal
            title="What are we shipping?"
            eyebrow="YOUR NEXT DELIVERY"
            onClose={() => setAdding(false)}
          >
            <p className="modal-description">
              Choose files or folders from anywhere on your device. We share them directly from
              their original locations.
            </p>
            <div className="add-options">
              <button className="movie-option" onClick={() => void pickLibrary()} disabled={!!busy}>
                <Film size={23} />
                <strong>Movie folders</strong>
                <span>
                  Pick a folder once. Every movie inside can be watched or downloaded, now and after
                  a restart.
                </span>
                <ArrowUpRight size={15} />
              </button>
              <button onClick={() => pick(false)} disabled={!!busy}>
                <FilePlus2 size={23} />
                <strong>Choose files</strong>
                <span>One file or a whole selection</span>
                <ArrowUpRight size={15} />
              </button>
              <button onClick={() => pick(true)} disabled={!!busy}>
                <FolderPlus size={23} />
                <strong>Choose folders</strong>
                <span>One ZIP. Videos inside can also be streamed</span>
                <ArrowUpRight size={15} />
              </button>
            </div>
            <div className="or-divider">
              <span />
              or paste your paths
              <span />
            </div>
            <label className="path-label" htmlFor="paths">
              ORIGINAL FILE OR FOLDER PATHS
            </label>
            <textarea
              id="paths"
              value={pathText}
              onChange={(event) => setPathText(event.target.value)}
              placeholder={'C:\\Users\\You\\Documents\\Project.pdf\nD:\\Photos\\Summer'}
              rows={4}
              spellCheck={false}
              autoFocus
            />
            <p className="field-hint">One absolute path per line. Quoted paths are welcome.</p>
            <div className="modal-actions">
              <span>
                <ShieldCheck size={13} /> Zero copying. Zero moving.
              </span>
              <button
                className="button primary"
                onClick={() => addPaths(pathsFromText(pathText))}
                disabled={!pathText.trim() || !!busy}
              >
                <Plus size={15} />
                {busy === 'add_paths' ? 'Inspecting sources…' : 'Add to shared files'}
              </button>
            </div>
          </Modal>
        )}
        {sharing && server.online && server.url && (
          <ShareModal
            base={server.url}
            pin={server.pin}
            item={sharing.item}
            mode={settings.mode}
            onCopy={copy}
            onClose={() => setSharing(null)}
          />
        )}
        {deleting && (
          <Modal
            title="Delete the original after delivery?"
            eyebrow="PERMANENT SOURCE DELETION"
            onClose={() => setDeleting(null)}
          >
            <div className="danger-callout">
              <ShieldCheck size={22} />
              <p>
                This permanently deletes{' '}
                <strong>
                  {deleting.isDirectory
                    ? 'the original folder and its downloaded contents'
                    : 'the original file'}
                </strong>{' '}
                after a complete download and a saved-file confirmation from the receiver.
              </p>
            </div>
            <code className="source-confirm-path">{deleting.sourcePath}</code>
            <p className="modal-description">
              Changed files are kept. Previews and incomplete downloads never trigger deletion. Type{' '}
              <strong>DELETE</strong> to enable this for “{deleting.name}”.
            </p>
            <input
              className="confirmation-input"
              aria-label="Type DELETE to confirm"
              value={deleteText}
              onChange={(event) => setDeleteText(event.target.value)}
              placeholder="DELETE"
              autoComplete="off"
            />
            <div className="modal-actions">
              <button className="button" onClick={() => setDeleting(null)}>
                Keep the original
              </button>
              <button
                className="button danger"
                disabled={deleteText !== 'DELETE' || !!busy}
                onClick={async () => {
                  if (
                    await run(
                      'set_delete_after',
                      { id: deleting.id, enabled: true, confirmPath: deleting.sourcePath },
                      'Deletion enabled for this item. It waits for a saved-file confirmation.',
                    )
                  )
                    setDeleting(null);
                }}
              >
                Enable source deletion
              </button>
            </div>
          </Modal>
        )}
        {help && (
          <Modal
            title="From here to there. Effortlessly."
            eyebrow="A LITTLE GUIDANCE"
            onClose={() => setHelp(false)}
          >
            <div className="help-steps">
              {[
                {
                  icon: Upload,
                  title: '01 / Add your originals',
                  text: 'Drop files or folders, choose them, or paste absolute paths. Nothing is copied into the app.',
                },
                {
                  icon: Power,
                  title: '02 / Open the door',
                  text: 'Start your server. Local mode works on the same network. Global mode creates a temporary HTTPS tunnel.',
                },
                {
                  icon: QrCode,
                  title: '03 / Send something good',
                  text: 'Share the link and PIN, or a QR code. Your receiver needs only a browser. Individual files support pause and resume.',
                },
              ].map(({ icon: Icon, title, text }) => (
                <div key={title}>
                  <span>
                    <Icon size={20} />
                  </span>
                  <div>
                    <h3>{title}</h3>
                    <p>{text}</p>
                  </div>
                </div>
              ))}
            </div>
            <div className="help-note">
              <Network size={16} />
              <p>
                On a local network, allow UFS through Windows Firewall on your private network if
                prompted. Global links are temporary and work while this app’s tunnel is running.
              </p>
            </div>
            <button
              className="button primary full-width-button"
              onClick={() => {
                setHelp(false);
                setAdding(true);
              }}
            >
              Let’s ship something <ArrowUpRight size={15} />
            </button>
          </Modal>
        )}
        <AnimatePresence>
          {dragging && (
            <motion.div
              className="drag-overlay"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0 }}
            >
              <motion.div
                initial={{ scale: 0.9, y: 16 }}
                animate={{ scale: 1, y: 0 }}
                transition={spring}
              >
                <span>
                  <Upload size={40} strokeWidth={1.3} />
                </span>
                <h2>Drop something good.</h2>
                <p>Files and folders welcome. Originals stay in place.</p>
              </motion.div>
            </motion.div>
          )}
        </AnimatePresence>
        <Toasts
          toasts={toasts}
          dismiss={(id) => setToasts((old) => old.filter((toast) => toast.id !== id))}
        />
      </div>
    </MotionConfig>
  );
}

function Metric({
  label,
  value,
  icon: Icon,
  tone,
  foot,
  badge,
}: {
  label: string;
  value: string;
  icon: typeof Activity;
  tone: string;
  foot: string;
  badge: string;
}) {
  const [number, ...unit] = value.split(' ');
  return (
    <section className={`panel metric ${tone}`}>
      <div className="metric-heading">
        <span>{label}</span>
        <span className="metric-icon">
          <Icon size={15} strokeWidth={1.7} />
        </span>
      </div>
      <div className="metric-value">
        <RollingText value={number} />
        <small>{unit.join(' ')}</small>
      </div>
      <div className="metric-foot">
        <span>{foot}</span>
        <span className="metric-indicator">
          <i />
          <i />
          <i />
          <i />
          <i />
        </span>
      </div>
      <span className="sr-only">{badge}</span>
    </section>
  );
}
function PeersPanel({
  peers,
  online,
  onShare,
}: {
  peers: Snapshot['peers'];
  online: boolean;
  onShare: () => void;
}) {
  return (
    <section className="panel peers-panel">
      <div className="panel-heading">
        <span className="panel-title">
          Connected peers{' '}
          <span className="count-badge">{peers.length.toString().padStart(2, '0')}</span>
        </span>
        <span className="peer-live">
          <i /> LIVE
        </span>
      </div>
      {peers.length ? (
        <div className="peer-list">
          <AnimatePresence initial={false}>
            {peers.map((peer) => (
              <motion.div
                className="peer"
                key={peer.id}
                layout="position"
                initial={{ opacity: 0, x: 24 }}
                animate={{ opacity: 1, x: 0 }}
                exit={{ opacity: 0, x: 24 }}
                transition={spring}
              >
                <span className="peer-device">
                  <Smartphone size={18} />
                </span>
                <div>
                  <strong>{peer.device}</strong>
                  <span>{peer.ip}</span>
                </div>
                <span className={`peer-status ${peer.activeTransfers ? 'receiving' : ''}`}>
                  <i />
                  {peer.activeTransfers ? 'Receiving' : 'Connected'}
                </span>
              </motion.div>
            ))}
          </AnimatePresence>
        </div>
      ) : (
        <div className="peers-empty">
          <div className={`peer-orbit ${online ? 'searching' : ''}`}>
            <span />
            <span />
            <Smartphone size={25} strokeWidth={1.4} />
            <i />
          </div>
          <h3>Better, together.</h3>
          <p>
            Your people show up here.
            <br />
            Share a link to bring them closer.
          </p>
          <button className="text-button" onClick={onShare} disabled={!online}>
            Invite a connection <ArrowUpRight size={13} />
          </button>
        </div>
      )}
    </section>
  );
}
function ShareModal({
  base,
  pin,
  item,
  mode,
  onCopy,
  onClose,
}: {
  base: string;
  pin: string;
  item?: SharedItem;
  mode: string;
  onCopy: (value: string, message?: string) => Promise<void>;
  onClose: () => void;
}) {
  const [includePin, setIncludePin] = useState(false),
    [copied, setCopied] = useState(false);
  const standard = shareUrl(base, item?.id),
    smart = shareUrl(base, item?.id, pin);
  return (
    <Modal
      title="Good things are better shared."
      eyebrow="YOUR INVITATION TO CONNECT"
      onClose={onClose}
    >
      <p className="modal-description">
        {item ? (
          <>
            Send “<strong>{item.name}</strong>” on its way.
          </>
        ) : (
          'One link brings them to your shared library.'
        )}{' '}
        {mode === 'lan'
          ? 'Your receiver should be on the same local network.'
          : 'Anyone with the link and PIN can connect while this session runs.'}
      </p>
      <div className="qr-area">
        <div className="qr-frame" key={includePin ? 'smart' : 'standard'}>
          <QRCodeSVG
            value={includePin ? smart : standard}
            size={184}
            marginSize={1}
            level="M"
            bgColor="#ffffff"
            fgColor="#0B0E14"
            title="Scan to open this sharing session"
          />
        </div>
        <span>
          <Smartphone size={13} /> A little scan. A direct connection.
        </span>
      </div>
      <div className="share-pin">
        <span>
          <KeyRound size={14} /> SESSION {pin.length <= 6 ? 'PIN' : 'PASSWORD'}
        </span>
        <button onClick={() => onCopy(pin, 'Session PIN copied.')} title="Copy session credential">
          {pin}
          <Copy size={13} />
        </button>
      </div>
      <label className="share-link-label">SHARING LINK</label>
      <div className="share-link">
        <code>{standard}</code>
        <button
          className="icon-button"
          aria-label="Copy standard sharing link"
          onClick={async () => {
            await onCopy(standard);
            setCopied(true);
            window.setTimeout(() => setCopied(false), 2500);
          }}
        >
          <Swap id={copied ? 'copied' : 'copy'}>
            {copied ? <Check size={17} /> : <Copy size={17} />}
          </Swap>
        </button>
      </div>
      <label className="qr-pin-toggle">
        <input
          type="checkbox"
          checked={includePin}
          onChange={(event) => setIncludePin(event.target.checked)}
        />{' '}
        Include PIN in the QR code <span>Trusted recipients</span>
      </label>
      <div className="share-actions">
        <button className="button primary" onClick={() => onCopy(standard)}>
          <Link2 size={15} /> Copy standard link
        </button>
        <button
          className="button"
          onClick={() => onCopy(smart, 'Link with PIN copied. Share it privately.')}
        >
          <KeyRound size={14} /> Copy link with PIN
        </button>
      </div>
      <p className="share-foot">
        <ShieldCheck size={12} /> Standard links ask for a PIN. Links with a PIN grant access
        directly.
      </p>
      {mode === 'global' && (
        <p className="share-foot">
          New tunnel addresses can take a minute to resolve. Retry shortly if the link is not
          reachable yet.
        </p>
      )}
    </Modal>
  );
}
