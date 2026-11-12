import { useState } from 'react';
import { Cable, ChevronDown, Globe2, Power, QrCode, Radio, Settings2, Wifi } from 'lucide-react';
import type { Settings, Snapshot } from '../types';

export default function ServerPanel({
  snapshot,
  busy,
  onToggle,
  onChange,
  onShare,
  onSettings,
}: {
  snapshot: Snapshot;
  busy: string | null;
  onToggle: () => void;
  onChange: (settings: Partial<Settings>) => Promise<boolean>;
  onShare: () => void;
  onSettings: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const { server, settings } = snapshot;
  const locked = server.online || !!busy;
  return (
    <section className={`server-panel panel ${server.online ? 'online' : ''}`}>
      <div className="server-primary-row">
        <div className="server-summary">
          <span className="server-symbol">
            <Radio size={24} strokeWidth={1.6} />
          </span>
          <div>
            <strong>
              Sharing server{' '}
              <span className={`status-pill ${server.online ? 'online' : ''}`}>
                <i />
                {server.tunnelStatus === 'connecting'
                  ? 'CONNECTING'
                  : server.online
                    ? 'ONLINE'
                    : 'OFFLINE'}
              </span>
            </strong>
            <span>
              {server.online
                ? server.url || 'Creating your internet connection…'
                : 'Add your files, then start sharing.'}
            </span>
          </div>
        </div>
        <div className="server-primary-actions">
          {server.online && server.url && (
            <button className="button violet" onClick={onShare} disabled={!!busy}>
              <QrCode size={18} /> Share this session
            </button>
          )}
          <button
            className={`server-toggle ${server.online ? 'stop' : ''}`}
            onClick={onToggle}
            disabled={!!busy}
          >
            <Power size={18} />
            <span>
              {busy === 'start_server'
                ? settings.mode === 'global'
                  ? 'Opening tunnel…'
                  : 'Starting…'
                : busy === 'stop_server'
                  ? 'Stopping…'
                  : server.online
                    ? 'Stop server'
                    : 'Start server'}
            </span>
          </button>
        </div>
      </div>
      <div className="connection-summary-line">
        <span>
          {settings.mode === 'lan' ? <Wifi size={16} /> : <Globe2 size={16} />}
          {settings.mode === 'lan' ? 'Local Wi-Fi' : 'Internet sharing'}
          <span className="connection-port">
            Port {server.online ? server.port : settings.port}
          </span>
        </span>
        <button
          className="connection-options-button"
          aria-expanded={expanded}
          aria-controls="connection-options"
          onClick={() => setExpanded(!expanded)}
        >
          <Settings2 size={16} /> Connection options{' '}
          <ChevronDown size={15} className={expanded ? 'rotated' : ''} />
        </button>
      </div>
      {expanded && (
        <div className="server-options" id="connection-options">
          <div className="server-option">
            <span>Sharing mode</span>
            <div className="mode-switch">
              <button
                className={settings.mode === 'lan' ? 'selected' : ''}
                disabled={locked}
                onClick={() => onChange({ mode: 'lan' })}
              >
                <Wifi size={16} />
                Local
              </button>
              <button
                className={settings.mode === 'global' ? 'selected' : ''}
                disabled={locked}
                onClick={() => onChange({ mode: 'global' })}
              >
                <Globe2 size={16} />
                Global
              </button>
            </div>
          </div>
          <div className="server-option adapter-option">
            <label htmlFor="adapter">Network adapter</label>
            <div className="adapter-select">
              <Cable size={17} />
              <select
                id="adapter"
                value={settings.interfaceIp || ''}
                disabled={locked || settings.mode === 'global'}
                onChange={(event) => onChange({ interfaceIp: event.target.value || null })}
              >
                <option value="">Auto-detect adapter</option>
                {snapshot.interfaces.map((adapter) => (
                  <option value={adapter.ip} key={adapter.ip}>
                    {adapter.name} · {adapter.ip}
                  </option>
                ))}
              </select>
              <ChevronDown size={14} />
            </div>
          </div>
          <div className="server-option port-option">
            <span>Preferred port</span>
            <button className="port-settings-button" onClick={onSettings}>
              {settings.port}
              <span>Edit in Settings</span>
            </button>
          </div>
        </div>
      )}
    </section>
  );
}
