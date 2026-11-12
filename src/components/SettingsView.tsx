import { useEffect, useState } from 'react';
import {
  ArrowUpRight,
  Bell,
  Check,
  Clock3,
  Eye,
  EyeOff,
  Gauge,
  KeyRound,
  Monitor,
  Network,
  ShieldCheck,
  Volume2,
  Clipboard,
  Power,
} from 'lucide-react';
import { Toggle } from './ui';
import type { Settings, Snapshot } from '../types';

export default function SettingsView({
  snapshot,
  busy,
  onSave,
}: {
  snapshot: Snapshot;
  busy: boolean;
  onSave: (settings: Settings) => Promise<boolean>;
}) {
  const settingsKey = JSON.stringify(snapshot.settings);
  const [draft, setDraft] = useState(snapshot.settings),
    [reveal, setReveal] = useState(false);
  useEffect(() => {
    setDraft(JSON.parse(settingsKey) as Settings);
  }, [settingsKey]);
  const dirty = JSON.stringify(draft) !== settingsKey,
    online = snapshot.server.online;
  const set = <K extends keyof Settings>(key: K, value: Settings[K]) =>
    setDraft((old) => ({ ...old, [key]: value }));
  return (
    <div className="settings-view">
      <div className="settings-intro">
        <span>
          <ShieldCheck size={16} /> Your session. Your rules.
        </span>
        <p>Set things up once. Let the files do the travelling.</p>
        <button className="button primary" onClick={() => onSave(draft)} disabled={!dirty || busy}>
          <Check size={15} />
          {busy ? 'Saving…' : 'Save settings'}
        </button>
      </div>
      <div className="settings-grid">
        <section className="panel settings-card">
          <div className="settings-card-title">
            <span className="settings-icon">
              <Network size={19} />
            </span>
            <div>
              <h2>Network & access</h2>
              <p>A private door to your files.</p>
            </div>
          </div>
          <div className="form-field">
            <label htmlFor="setting-mode">Sharing mode</label>
            <select
              id="setting-mode"
              value={draft.mode}
              disabled={online}
              onChange={(e) => set('mode', e.target.value as Settings['mode'])}
            >
              <option value="lan">Same Wi-Fi · Local network</option>
              <option value="global">Anywhere · Internet tunnel</option>
            </select>
          </div>
          <div className="form-split">
            <div className="form-field">
              <label htmlFor="setting-port">Preferred port</label>
              <input
                id="setting-port"
                type="number"
                min="1"
                max="65535"
                value={draft.port}
                disabled={online}
                onChange={(e) => set('port', Number(e.target.value))}
              />
            </div>
            <div className="form-field">
              <label htmlFor="setting-adapter">Network adapter</label>
              <select
                id="setting-adapter"
                value={draft.interfaceIp || ''}
                disabled={online}
                onChange={(e) => set('interfaceIp', e.target.value || null)}
              >
                <option value="">Automatic</option>
                {snapshot.interfaces.map((adapter) => (
                  <option value={adapter.ip} key={adapter.ip}>
                    {adapter.name} · {adapter.ip}
                  </option>
                ))}
              </select>
            </div>
          </div>
          <div className="form-field">
            <label htmlFor="setting-pin">
              <KeyRound size={12} /> Session PIN or password
            </label>
            <div className="password-field">
              <input
                id="setting-pin"
                type={reveal ? 'text' : 'password'}
                value={draft.pin}
                disabled={online}
                onChange={(e) => set('pin', e.target.value)}
                maxLength={128}
                placeholder="Auto-generate a fresh 6-digit PIN"
                autoComplete="off"
              />
              <button
                className="icon-button"
                onClick={() => setReveal(!reveal)}
                aria-label={reveal ? 'Hide password' : 'Show password'}
              >
                {reveal ? <EyeOff size={15} /> : <Eye size={15} />}
              </button>
            </div>
            <small>
              Leave empty for a new PIN each session. Or use 4–6 digits or an 8–128 character
              password.
            </small>
          </div>
          {online && (
            <p className="field-hint">
              <span className="status-dot" /> Stop the server to change connection settings.
            </p>
          )}
        </section>
        <section className="panel settings-card">
          <div className="settings-card-title">
            <span className="settings-icon purple">
              <Clock3 size={19} />
            </span>
            <div>
              <h2>On your terms</h2>
              <p>Sharing that knows when to stop.</p>
            </div>
          </div>
          <div className="setting-row">
            <span>
              <Power size={17} />
              <span>
                One delivery, then done
                <small>
                  Stop after one complete download. Source deletion waits for a saved-file receipt.
                </small>
              </span>
            </span>
            <Toggle
              value={draft.autoStop}
              onChange={(v) => set('autoStop', v)}
              label="Auto-stop server after one full download"
            />
          </div>
          <div className="form-field">
            <label htmlFor="setting-expiry">Auto-expire session after</label>
            <select
              id="setting-expiry"
              value={draft.expiresMinutes || ''}
              disabled={online}
              onChange={(e) =>
                set('expiresMinutes', e.target.value ? Number(e.target.value) : null)
              }
            >
              <option value="">Never · I’ll stop it myself</option>
              <option value="15">15 minutes</option>
              <option value="30">30 minutes</option>
              <option value="60">1 hour</option>
            </select>
          </div>
          <div className="form-field">
            <label htmlFor="setting-bandwidth">
              <Gauge size={13} /> Bandwidth per client
            </label>
            <select
              id="setting-bandwidth"
              value={draft.bandwidthMbps || ''}
              onChange={(e) => set('bandwidthMbps', e.target.value ? Number(e.target.value) : null)}
            >
              <option value="">Unlimited · Full speed ahead</option>
              <option value="10">10 MB/s</option>
              <option value="25">25 MB/s</option>
              <option value="50">50 MB/s</option>
            </select>
            <small>Shared across all concurrent downloads from each connected client.</small>
          </div>
          <div className="setting-callout">
            <ShieldCheck size={18} />
            <p>
              Every download requires a signed session cookie. Stopping the server revokes all
              authenticated receiver sessions.
            </p>
          </div>
        </section>
        <section className="panel settings-card full-width">
          <div className="settings-card-title">
            <span className="settings-icon blue">
              <Monitor size={19} />
            </span>
            <div>
              <h2>Feels right at home</h2>
              <p>Small details. A smoother desktop.</p>
            </div>
          </div>
          <div className="desktop-settings">
            <div className="setting-row">
              <span>
                <Monitor size={17} />
                <span>
                  Close to system tray<small>Keep your server running in the background.</small>
                </span>
              </span>
              <Toggle
                value={draft.minimizeToTray}
                onChange={(v) => set('minimizeToTray', v)}
                label="Minimize to system tray on close"
              />
            </div>
            <div className="setting-row">
              <span>
                <Bell size={17} />
                <span>
                  Desktop notifications<small>A heads-up when a delivery is complete.</small>
                </span>
              </span>
              <Toggle
                value={draft.notifications}
                onChange={(v) => set('notifications', v)}
                label="Desktop notifications"
              />
            </div>
            <div className="setting-row">
              <span>
                <Volume2 size={17} />
                <span>
                  Delivery chime<small>A little sound for a successful transfer.</small>
                </span>
              </span>
              <Toggle
                value={draft.sound}
                onChange={(v) => set('sound', v)}
                label="Delivery chime"
              />
            </div>
            <div className="setting-row">
              <span>
                <Clipboard size={17} />
                <span>
                  Watch copied file paths
                  <small>
                    While hidden, offer to share paths you copy. Files are added only when you
                    choose.
                  </small>
                </span>
              </span>
              <Toggle
                value={draft.clipboardWatch}
                onChange={(v) => set('clipboardWatch', v)}
                label="Watch clipboard for file paths while in background"
              />
            </div>
          </div>
        </section>
      </div>
      <p className="settings-foot">
        <ShieldCheck size={13} /> Files and session passwords are never saved in your settings.{' '}
        <span>
          Ultimate File Shipper <ArrowUpRight size={12} /> v0.1.0
        </span>
      </p>
    </div>
  );
}
