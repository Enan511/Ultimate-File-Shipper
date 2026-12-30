import { useEffect, useRef } from 'react';
import { AnimatePresence, motion } from 'framer-motion';
import type { ReactNode } from 'react';
import {
  X,
  File,
  Folder,
  FileImage,
  FileVideo2,
  FileAudio2,
  FileArchive,
  FileText,
  Check,
  AlertCircle,
} from 'lucide-react';
import type { SharedItem } from '../types';
import { spring } from './motion';

export function FileGlyph({ item }: { item: SharedItem }) {
  const Icon = item.isDirectory
    ? Folder
    : item.mime.startsWith('image/')
      ? FileImage
      : item.mime.startsWith('video/')
        ? FileVideo2
        : item.mime.startsWith('audio/')
          ? FileAudio2
          : /zip|compressed/.test(item.mime)
            ? FileArchive
            : /pdf|text/.test(item.mime)
              ? FileText
              : File;
  const color = item.isDirectory
    ? 'amber'
    : item.mime.startsWith('image/')
      ? 'purple'
      : item.mime.startsWith('video/')
        ? 'blue'
        : item.mime.startsWith('audio/')
          ? 'pink'
          : 'mint';
  return (
    <span className={`file-glyph ${color}`}>
      <Icon size={20} strokeWidth={1.65} />
    </span>
  );
}
export function Toggle({
  value,
  onChange,
  label,
  disabled = false,
}: {
  value: boolean;
  onChange: (value: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={value}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!value)}
      className={`toggle ${value ? 'on' : ''}`}
    >
      <span />
    </button>
  );
}
export function Modal({
  title,
  eyebrow,
  children,
  onClose,
  wide = false,
}: {
  title: string;
  eyebrow?: string;
  children: ReactNode;
  onClose: () => void;
  wide?: boolean;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    ref.current?.showModal();
  }, []);
  return (
    <dialog
      ref={ref}
      className={`modal ${wide ? 'wide' : ''}`}
      onClose={onClose}
      onClick={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="modal-inner">
        <div className="modal-heading">
          <div>
            {eyebrow && <span className="eyebrow">{eyebrow}</span>}
            <h2>{title}</h2>
          </div>
          <button className="icon-button" onClick={onClose} aria-label="Close dialog">
            <X size={18} />
          </button>
        </div>
        {children}
      </div>
    </dialog>
  );
}
export interface Toast {
  id: number;
  message: string;
  error?: boolean;
  action?: { label: string; onClick: () => void };
}
export function Toasts({ toasts, dismiss }: { toasts: Toast[]; dismiss: (id: number) => void }) {
  return (
    <div className="toasts" aria-live="polite">
      <AnimatePresence mode="popLayout">
        {toasts.map((toast) => (
          <motion.div
            className={`toast ${toast.error ? 'error' : ''}`}
            key={toast.id}
            layout="position"
            initial={{ opacity: 0, y: 24, scale: 0.92 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, x: 40 }}
            transition={spring}
          >
            {toast.error ? <AlertCircle size={18} /> : <Check size={18} />}
            <span>{toast.message}</span>
            {toast.action && (
              <button
                className="toast-action"
                onClick={() => {
                  toast.action!.onClick();
                  dismiss(toast.id);
                }}
              >
                {toast.action.label}
              </button>
            )}
            <button
              className="icon-button"
              aria-label="Dismiss notification"
              onClick={() => dismiss(toast.id)}
            >
              <X size={14} />
            </button>
            {!toast.action && <i className="toast-life" />}
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  );
}
