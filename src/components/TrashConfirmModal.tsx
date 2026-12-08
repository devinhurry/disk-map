import { useI18n } from "../i18n";
import { formatBytes } from "../utils/format";

interface TrashConfirmModalProps {
  name: string;
  path: string;
  allocatedBytes: number;
  busy: boolean;
  onCancel: () => void;
  onConfirm: () => void;
}

export function TrashConfirmModal({
  name,
  path,
  allocatedBytes,
  busy,
  onCancel,
  onConfirm,
}: TrashConfirmModalProps) {
  const { messages } = useI18n();

  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-labelledby="trash-modal-title">
      <div className="modal-sheet">
        <h3 id="trash-modal-title">{messages.trashModal.title}</h3>
        <p className="modal-desc">{messages.trashModal.desc}</p>
        <div className="modal-target-box">
          <div className="modal-target-name">
            <span>{name}</span>
            <strong>{formatBytes(allocatedBytes)}</strong>
          </div>
          <div className="modal-target-path">{path}</div>
        </div>
        <div className="modal-actions">
          <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
            {messages.trashModal.cancel}
          </button>
          <button type="button" className="btn-danger-solid" onClick={onConfirm} disabled={busy}>
            {busy ? messages.trashModal.moving : messages.trashModal.confirm}
          </button>
        </div>
      </div>
    </div>
  );
}
