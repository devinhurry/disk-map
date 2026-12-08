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
  return (
    <div className="modal-backdrop" role="dialog" aria-modal="true" aria-labelledby="trash-modal-title">
      <div className="modal-sheet">
        <h3 id="trash-modal-title">确认移到废纸篓？</h3>
        <p className="modal-desc">
          将以下项目移入 macOS 废纸篓（不会永久擦除，可随时在废纸篓中放回原处）：
        </p>
        <div className="modal-target-box">
          <div className="modal-target-name">
            <span>{name}</span>
            <strong>{formatBytes(allocatedBytes)}</strong>
          </div>
          <div className="modal-target-path">{path}</div>
        </div>
        <div className="modal-actions">
          <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
            取消
          </button>
          <button type="button" className="btn-danger-solid" onClick={onConfirm} disabled={busy}>
            {busy ? "正在移动..." : "移到废纸篓"}
          </button>
        </div>
      </div>
    </div>
  );
}
