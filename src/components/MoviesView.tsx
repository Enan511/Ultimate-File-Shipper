import {
  Film,
  Folder,
  FolderPlus,
  Power,
  QrCode,
  RefreshCw,
  Trash2,
  TriangleAlert,
} from 'lucide-react';
import { formatBytes } from '../lib/format';
import type { Snapshot } from '../types';

export default function MoviesView({
  library,
  online,
  busy,
  onPick,
  onKeep,
  onRefresh,
  onRemove,
  onToggle,
  onShare,
}: {
  library: Snapshot['library'];
  online: boolean;
  busy: string | null;
  onPick: () => void;
  onKeep: (path: string) => void;
  onRefresh: () => void;
  onRemove: (id: string) => void;
  onToggle: () => void;
  onShare: () => void;
}) {
  const { roots, scanning } = library;
  const movies = roots.reduce((sum, root) => sum + root.movies, 0);
  return (
    <section className="panel files-panel full movies-panel">
      <div className="panel-heading">
        <div>
          <span className="panel-title">
            Movie folders <span className="count-badge">{roots.length}</span>
          </span>
          <p>
            {scanning || busy === 'add_library_folders'
              ? 'Looking for movies…'
              : 'Receivers can open these folders. New movies appear automatically.'}
          </p>
        </div>
        {roots.length > 0 && (
          <div className="movies-actions">
            <button className="button small" onClick={onRefresh} disabled={!!busy || scanning}>
              <RefreshCw size={14} /> Refresh
            </button>
            <button className="button small" onClick={onPick} disabled={!!busy}>
              <FolderPlus size={14} /> Add folders
            </button>
          </div>
        )}
      </div>
      {roots.length > 0 ? (
        <>
          <ul className="movie-folders">
            {roots.map((root) => (
              <li key={root.id}>
                <span className="file-glyph amber">
                  <Folder size={20} strokeWidth={1.65} />
                </span>
                <div>
                  <span className="file-name" title={root.name}>
                    {root.name}
                  </span>
                  <span className="file-path" title={root.path}>
                    {root.path}
                  </span>
                </div>
                {!root.saved && (
                  <button
                    className="button small"
                    onClick={() => onKeep(root.path)}
                    disabled={!!busy}
                    title="From Shared files. Keep it here after a restart."
                  >
                    Remember folder
                  </button>
                )}
                {root.available || scanning ? (
                  <span className="file-size">
                    {root.movies} {root.movies === 1 ? 'movie' : 'movies'}
                    <small>{formatBytes(root.size)}</small>
                  </span>
                ) : (
                  <span className="folder-missing">
                    <TriangleAlert size={14} /> Folder not found
                  </span>
                )}
                <button
                  className="icon-button remove"
                  disabled={!!busy}
                  onClick={() => onRemove(root.id)}
                  aria-label={`Remove movie folder ${root.name}`}
                  title="Stop sharing this folder"
                >
                  <Trash2 size={15} />
                </button>
              </li>
            ))}
          </ul>
          <div className="table-footer">
            <span>
              {online
                ? 'Open the sharing link on your other device to browse and stream.'
                : 'Start the server to browse these movies from another device.'}
            </span>
            {online ? (
              <button className="button violet" onClick={onShare} disabled={!!busy}>
                <QrCode size={16} /> Share this session
              </button>
            ) : (
              <button
                className="button primary"
                onClick={onToggle}
                disabled={!!busy || movies === 0}
              >
                <Power size={16} /> Start server
              </button>
            )}
          </div>
        </>
      ) : (
        <div className="movies-empty">
          <Film size={34} strokeWidth={1.3} />
          <h3>Pick the folders that hold your movies.</h3>
          <p>Everything inside, including subfolders, can be browsed from your other devices.</p>
          <button className="button primary" onClick={onPick} disabled={!!busy}>
            <FolderPlus size={16} /> Choose movie folders
          </button>
        </div>
      )}
    </section>
  );
}
