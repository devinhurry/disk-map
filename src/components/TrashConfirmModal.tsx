import { useEffect, useId, useRef, useState } from "react";
import { inspectTrashTarget } from "../api";
import { useI18n } from "../i18n";
import type { TrashPreflight } from "../types";
import { formatBytes, formatCount } from "../utils/format";

interface TrashConfirmModalProps {
  name: string;
  path: string;
  allocatedBytes: number;
  busy: boolean;
  onCancel: () => void;
  onConfirm: (token: string, name: string, permanent: boolean) => void;
}

export function TrashConfirmModal({
  name,
  path,
  allocatedBytes,
  busy,
  onCancel,
  onConfirm,
}: TrashConfirmModalProps) {
  const { locale, messages } = useI18n();
  const confirmationId = useId();
  const [typed, setTyped] = useState("");
  const [permanent, setPermanent] = useState(false);
  const [checking, setChecking] = useState(true);
  const [preflight, setPreflight] = useState<TrashPreflight | null>(null);
  const [preflightError, setPreflightError] = useState<string | null>(null);

  const inspection = useRef<{ path: string; promise: Promise<TrashPreflight> } | null>(null);

  useEffect(() => {
    let cancelled = false;
    setChecking(true);
    setPreflight(null);
    setPreflightError(null);

    // StrictMode replays effects; share the in-flight read instead of starting it twice.
    if (inspection.current?.path !== path) {
      inspection.current = { path, promise: inspectTrashTarget(path) };
    }
    inspection.current.promise
      .then((result) => {
        if (!cancelled) {
          setPreflight(result);
          setChecking(false);
        }
      })
      .catch((err) => {
        if (!cancelled) {
          const text =
            typeof err === "string" ? err : err instanceof Error ? err.message : String(err);
          setPreflightError(text);
          setChecking(false);
        }
      });

    return () => {
      cancelled = true;
    };
  }, [path]);

  const activeHandles = preflight?.active_handles ?? [];
  const hasActiveHandles = activeHandles.length > 0;
  const visibleHandles = activeHandles.slice(0, 5);
  const extraHandleCount = Math.max(0, activeHandles.length - visibleHandles.length);
  const hasHardlinks = Boolean(preflight && preflight.hardlinked_files > 0);
  const hasSparse = Boolean(preflight && preflight.sparse_files > 0);
  const confirmDisabled =
    busy ||
    checking ||
    hasActiveHandles ||
    Boolean(preflightError) ||
    !preflight?.token ||
    (preflight.is_dir && typed !== preflight.name);

  return (
    <div
      className="modal-backdrop"
      role="dialog"
      aria-modal="true"
      aria-labelledby="trash-modal-title"
    >
      <div className="modal-sheet">
        <h3 id="trash-modal-title">
          {permanent ? messages.port.permanent : messages.trashModal.title}
        </h3>
        <p className="modal-desc">
          {permanent ? messages.port.permanentWarning : messages.trashModal.desc}
        </p>
        <div className="modal-target-box">
          <div className="modal-target-name">
            <span>{name}</span>
            <strong>{formatBytes(allocatedBytes)}</strong>
          </div>
          <div className="modal-target-path">{path}</div>
        </div>

        <div className="modal-preflight" aria-live="polite">
          {checking ? (
            <div className="modal-preflight-loading">{messages.trashModal.checking}</div>
          ) : preflightError ? (
            <div className="modal-preflight-warning" role="alert">
              <div className="modal-preflight-warning-title">
                {messages.trashModal.preflightFailed}
              </div>
              <div className="modal-preflight-warning-detail">{preflightError}</div>
            </div>
          ) : preflight ? (
            <>
              <div className="modal-preflight-row">
                <span className="modal-preflight-label">
                  {messages.trashModal.purposePrefix}:
                </span>{" "}
                <strong>{messages.purpose[preflight.purpose].label}</strong>
                <div className="modal-preflight-hint">
                  {messages.purpose[preflight.purpose].hint}
                </div>
              </div>

              {(hasHardlinks || hasSparse) && (
                <div className="modal-preflight-caveat">
                  {hasHardlinks && hasSparse
                    ? messages.trashModal.hardlinksAndSparseCaveat(
                        formatCount(preflight.hardlinked_files, locale),
                        formatCount(preflight.sparse_files, locale),
                      )
                    : hasHardlinks
                      ? messages.trashModal.hardlinksCaveat(
                          formatCount(preflight.hardlinked_files, locale),
                        )
                      : messages.trashModal.sparseCaveat(
                          formatCount(preflight.sparse_files, locale),
                        )}
                </div>
              )}

              {hasActiveHandles && (
                <div className="modal-preflight-warning" role="alert">
                  <div className="modal-preflight-warning-title">
                    {messages.trashModal.activeHandlesTitle}
                  </div>
                  <ul className="modal-handle-list">
                    {visibleHandles.map((handle) => (
                      <li key={`${handle.pid}-${handle.command}-${handle.path}`}>
                        PID {handle.pid} · {handle.command}
                      </li>
                    ))}
                  </ul>
                  {extraHandleCount > 0 && (
                    <div className="modal-handle-more">
                      {messages.trashModal.activeHandlesMore(extraHandleCount)}
                    </div>
                  )}
                </div>
              )}

              {!preflight.lsof_checked && (
                <div className="modal-preflight-note">{messages.trashModal.lsofSkipped}</div>
              )}

              {preflight.partial_inspection && (
                <div className="modal-preflight-note">
                  {messages.trashModal.partialInspection}
                </div>
              )}
            </>
          ) : null}
        </div>

        {preflight?.is_dir && (
          <div className="delete-name-label">
            <label htmlFor={confirmationId}>{messages.port.typeName}</label>
            <code id={`${confirmationId}-name`}>{preflight.name}</code>
            <input
              id={confirmationId}
              aria-describedby={`${confirmationId}-name`}
              autoFocus
              value={typed}
              disabled={busy}
              autoComplete="off"
              spellCheck={false}
              onChange={(e) => setTyped(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && !confirmDisabled)
                  onConfirm(preflight.token!, typed, permanent);
              }}
            />
          </div>
        )}
        <label className="permanent-option">
          <input
            type="checkbox"
            checked={permanent}
            disabled={busy}
            onChange={(e) => setPermanent(e.target.checked)}
          />
          {messages.port.permanent}
        </label>
        <div className="modal-actions">
          <button type="button" className="btn-secondary" onClick={onCancel} disabled={busy}>
            {messages.trashModal.cancel}
          </button>
          <button
            type="button"
            className="btn-danger-solid"
            onClick={() => {
              if (preflight && !confirmDisabled) onConfirm(preflight.token!, typed, permanent);
            }}
            disabled={confirmDisabled}
          >
            {busy
              ? messages.trashModal.moving
              : permanent
                ? messages.port.permanent
                : messages.trashModal.confirm}
          </button>
        </div>
      </div>
    </div>
  );
}
