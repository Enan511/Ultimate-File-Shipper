import {
  ArrowUpRight,
  Copy,
  QrCode,
  FolderPlus,
  Plus,
  Search,
  ShieldCheck,
  Trash2,
  Upload,
  FilePlus2,
  AlertTriangle,
} from 'lucide-react';
import { useState } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import { FileGlyph } from './ui';
import { Swap } from './motion';
import { formatBytes } from '../lib/format';
import type { SharedItem } from '../types';

interface Props {
  items: SharedItem[];
  online: boolean;
  busy: boolean;
  full?: boolean;
  showAdd?: boolean;
  onAdd: () => void;
  onPick: (directory: boolean) => void;
  onRemove: (item: SharedItem) => void;
  onDelete: (item: SharedItem) => void;
  onShare: (item?: SharedItem) => void;
  onCopy: (item: SharedItem) => void;
  onViewAll?: () => void;
}
export default function FilesTable({
  items,
  online,
  busy,
  full,
  showAdd = true,
  onAdd,
  onPick,
  onRemove,
  onDelete,
  onShare,
  onCopy,
  onViewAll,
}: Props) {
  const [search, setSearch] = useState(''),
    [filter, setFilter] = useState('all');
  const filtered = items.filter(
    (item) =>
      item.name.toLowerCase().includes(search.toLowerCase()) &&
      (filter === 'all' || (filter === 'folders') === item.isDirectory),
  );
  const visible = full ? filtered : filtered.slice(0, 4);
  return (
    <section className={`panel files-panel ${full ? 'full' : ''}`}>
      <div className="panel-heading">
        <div>
          <span className="panel-title">
            {full ? 'Your shared library' : 'Shared files'}{' '}
            <span className="count-badge">{items.length.toString().padStart(2, '0')}</span>
          </span>
          <p>Original locations. Zero duplication.</p>
        </div>
        {showAdd && (
          <button className="button small" onClick={onAdd} disabled={busy}>
            <Plus size={14} /> Add files
          </button>
        )}
      </div>
      {full && (
        <div className="file-toolbar">
          <div className="tabs compact">
            {[
              ['all', 'All items'],
              ['files', 'Files'],
              ['folders', 'Folders'],
            ].map(([key, label]) => (
              <button
                key={key}
                className={filter === key ? 'selected' : ''}
                onClick={() => setFilter(key)}
              >
                {label}
              </button>
            ))}
          </div>
          <label className="search">
            <Search size={15} />
            <input
              placeholder="Search your files…"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              aria-label="Search shared files"
            />
            <kbd>/</kbd>
          </label>
        </div>
      )}
      {items.length > 0 ? (
        <div className="file-table-scroll">
          <table className="file-table">
            <thead>
              <tr>
                <th>FILE NAME</th>
                <th>SIZE</th>
                <th>AFTER DOWNLOAD</th>
                <th aria-label="Actions" />
              </tr>
            </thead>
            <tbody>
              <AnimatePresence initial={false}>
                {visible.map((item) => (
                  <motion.tr
                    key={item.id}
                    className="file-row"
                    initial={{ opacity: 0, x: -14 }}
                    animate={{ opacity: 1, x: 0 }}
                    exit={{ opacity: 0, x: 28 }}
                    transition={{ duration: 0.2 }}
                  >
                    <td>
                      <div className="file-cell">
                        <FileGlyph item={item} />
                        <div>
                          <span className="file-name" title={item.name}>
                            {item.name}
                            {item.isDirectory && <span className="zip-label">ZIP</span>}
                          </span>
                          <span className="file-path" title={item.sourcePath}>
                            {item.sourcePath}
                          </span>
                        </div>
                      </div>
                    </td>
                    <td className="file-size">
                      {formatBytes(item.size)}
                      <small>
                        {item.isDirectory
                          ? `${item.fileCount} files`
                          : item.name.includes('.')
                            ? item.name.split('.').pop()?.toUpperCase()
                            : 'FILE'}
                      </small>
                    </td>
                    <td>
                      <button
                        className={`preserve-button ${item.deleteAfter ? 'armed' : ''}`}
                        disabled={busy}
                        onClick={() => onDelete(item)}
                        title={
                          item.deleteAfter
                            ? 'Disable deletion after saved download'
                            : 'Configure deletion after saved download'
                        }
                      >
                        <Swap id={item.deleteAfter ? 'armed' : 'safe'}>
                          {item.deleteAfter ? (
                            <AlertTriangle size={13} />
                          ) : (
                            <ShieldCheck size={13} />
                          )}
                        </Swap>
                        {item.deleteAfter ? 'Delete after save' : 'Keep original'}
                      </button>
                    </td>
                    <td>
                      <div className="row-actions">
                        <button
                          className="icon-button"
                          disabled={!online || busy}
                          onClick={() => onCopy(item)}
                          aria-label={`Copy link for ${item.name}`}
                          title="Copy standard link"
                        >
                          <Copy size={15} />
                        </button>
                        <button
                          className="icon-button qr-action"
                          disabled={!online || busy}
                          onClick={() => onShare(item)}
                          aria-label={`Share ${item.name}`}
                          title="Show QR code and sharing options"
                        >
                          <QrCode size={15} />
                        </button>
                        <button
                          className="icon-button remove"
                          disabled={busy}
                          onClick={() => onRemove(item)}
                          aria-label={`Remove share ${item.name}`}
                          title="Remove from sharing"
                        >
                          <Trash2 size={15} />
                        </button>
                      </div>
                    </td>
                  </motion.tr>
                ))}
              </AnimatePresence>
            </tbody>
          </table>
          {visible.length === 0 && <div className="no-results">No files match your search.</div>}
        </div>
      ) : (
        <div
          className="drop-zone"
          role="button"
          tabIndex={0}
          onClick={onAdd}
          onKeyDown={(event) => {
            if (event.key === 'Enter' || event.key === ' ') {
              event.preventDefault();
              onAdd();
            }
          }}
        >
          <span className="drop-art">
            <span />
            <span />
            <Upload size={25} strokeWidth={1.4} />
          </span>
          <h3>A drop is all it takes.</h3>
          <p>Drag files or folders here. They stay right where they are.</p>
          <div className="drop-buttons">
            <button
              className="button small"
              disabled={busy}
              onClick={(event) => {
                event.stopPropagation();
                onPick(false);
              }}
            >
              <FilePlus2 size={14} /> Choose files
            </button>
            <button
              className="text-button"
              disabled={busy}
              onClick={(event) => {
                event.stopPropagation();
                onPick(true);
              }}
            >
              <FolderPlus size={14} /> Add a folder
            </button>
          </div>
          <span className="drop-note">
            Or paste a path <span>↗</span>
          </span>
        </div>
      )}
      {items.length > 0 && (
        <div className="table-footer">
          <span>
            <ShieldCheck size={12} /> {formatBytes(items.reduce((sum, item) => sum + item.size, 0))}{' '}
            ready to share
          </span>
          {!full && onViewAll ? (
            <button className="text-button" onClick={onViewAll}>
              View all files <ArrowUpRight size={13} />
            </button>
          ) : (
            <button className="text-button" onClick={() => onPick(true)}>
              Add a folder <Plus size={13} />
            </button>
          )}
        </div>
      )}
    </section>
  );
}
