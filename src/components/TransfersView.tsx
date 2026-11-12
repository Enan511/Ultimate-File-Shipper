import { useState } from 'react';
import {
  ArrowDownToLine,
  ArrowUpRight,
  CheckCheck,
  CircleX,
  Clock3,
  Radio,
  Smartphone,
  X,
} from 'lucide-react';
import { formatBytes, formatEta } from '../lib/format';
import type { Transfer } from '../types';

export default function TransfersView({
  transfers,
  busy,
  onCancel,
}: {
  transfers: Transfer[];
  busy: boolean;
  onCancel: (id: string) => void;
}) {
  const [tab, setTab] = useState('active');
  const active = transfers.filter((t) => t.status === 'active'),
    history = transfers.filter((t) => t.status !== 'active');
  const shown = tab === 'active' ? active : history;
  return (
    <section className="panel transfers-panel">
      <div className="panel-heading">
        <div>
          <span className="panel-title">Every delivery, accounted for.</span>
          <p>Live progress and the story so far.</p>
        </div>
        <span className="live-label">
          <i /> LIVE
        </span>
      </div>
      <div className="transfers-tabs tabs">
        <button className={tab === 'active' ? 'selected' : ''} onClick={() => setTab('active')}>
          Active transfers <span>{active.length}</span>
        </button>
        <button className={tab === 'history' ? 'selected' : ''} onClick={() => setTab('history')}>
          Transfer history <span>{history.length}</span>
        </button>
      </div>
      <div className="transfer-list">
        {shown.map((transfer) => (
          <article className={`transfer-card ${transfer.status}`} key={transfer.id}>
            <div className="transfer-top">
              <span className="transfer-icon">
                {transfer.status === 'active' ? (
                  <ArrowUpRight size={22} />
                ) : transfer.status === 'completed' ? (
                  <CheckCheck size={22} />
                ) : (
                  <CircleX size={22} />
                )}
              </span>
              <div className="transfer-info">
                <h3>
                  {transfer.name} {transfer.preview && <span className="zip-label">PREVIEW</span>}
                </h3>
                <span>
                  <Smartphone size={11} /> {transfer.device} <i>·</i> {transfer.ip}
                </span>
              </div>
              {transfer.status === 'active' ? (
                <button
                  className="icon-button remove"
                  onClick={() => onCancel(transfer.id)}
                  disabled={busy}
                  aria-label={`Cancel transfer ${transfer.name}`}
                >
                  <X size={16} />
                </button>
              ) : (
                <span className={`transfer-status ${transfer.status}`}>{transfer.status}</span>
              )}
            </div>
            <div className="transfer-meter">
              <progress
                max={transfer.total || 1}
                value={
                  transfer.total
                    ? Math.min(transfer.bytes, transfer.total)
                    : transfer.status === 'completed'
                      ? 1
                      : undefined
                }
              />
              <div>
                <span>
                  {formatBytes(transfer.bytes)}
                  {transfer.total != null
                    ? ` / ${formatBytes(transfer.total)}`
                    : ' · Streaming ZIP'}
                </span>
                <span>
                  {transfer.status === 'active'
                    ? `${formatBytes(transfer.speedBps)}/s`
                    : new Intl.DateTimeFormat(undefined, {
                        hour: 'numeric',
                        minute: '2-digit',
                      }).format(transfer.startedAt * 1000)}
                  <i>·</i>
                  {transfer.status === 'active'
                    ? formatEta(transfer.etaSeconds)
                    : transfer.confirmed
                      ? 'Receiver confirmed saved'
                      : transfer.requiresConfirmation
                        ? 'Waiting for saved-file receipt'
                        : 'Transfer finished'}
                </span>
              </div>
            </div>
            {transfer.note && <p className="transfer-note">{transfer.note}</p>}
          </article>
        ))}
        {shown.length === 0 && (
          <div className="transfers-empty">
            <div className="empty-orbit">
              {tab === 'active' ? (
                <Radio size={27} strokeWidth={1.3} />
              ) : (
                <Clock3 size={27} strokeWidth={1.3} />
              )}
            </div>
            <h3>{tab === 'active' ? 'Room for your next delivery.' : 'A fresh start.'}</h3>
            <p>
              {tab === 'active'
                ? 'When someone starts a download, follow every byte right here.'
                : 'Completed, cancelled, and failed transfers will appear here.'}
            </p>
            <span>
              <ArrowDownToLine size={12} /> No transfers yet
            </span>
          </div>
        )}
      </div>
    </section>
  );
}
