import { useMemo, useState } from "react";
import type { AccessError } from "../types";

interface AccessErrorsViewProps {
  errors: AccessError[];
  onOpenFda: () => void;
  onRefreshFull: () => void;
}

export function AccessErrorsView({
  errors,
  onOpenFda,
  onRefreshFull,
}: AccessErrorsViewProps) {
  const [query, setQuery] = useState("");

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return errors;
    return errors.filter(
      (e) =>
        e.path.toLowerCase().includes(q) ||
        e.reason.toLowerCase().includes(q) ||
        e.detail.toLowerCase().includes(q),
    );
  }, [errors, query]);

  return (
    <section className="errors-panel">
      <div className="fda-banner">
        <div>
          <h3>存在 {errors.length} 个无法读取的路径</h3>
          <p>
            macOS 默认会拦截邮件、信息容器及部分系统目录。为 Disk Map 开启「完全磁盘访问权限」后重新扫描，即可补齐未定位空间。
          </p>
        </div>
        <div className="fda-actions">
          <button type="button" className="btn-secondary" onClick={onOpenFda}>
            打开系统权限设置
          </button>
          <button type="button" className="btn-primary-soft" onClick={onRefreshFull}>
            授权后重新扫描
          </button>
        </div>
      </div>

      <div className="errors-search-row">
        <input
          type="search"
          className="search-input"
          placeholder="筛选无法访问的路径..."
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <span className="errors-count-hint">
          显示 {filtered.length} / {errors.length} 条
        </span>
      </div>

      <div className="table-scroll">
        <table className="disk-table">
          <thead>
            <tr>
              <th>路径</th>
              <th>原因</th>
              <th>系统详情</th>
            </tr>
          </thead>
          <tbody>
            {filtered.slice(0, 500).map((err, idx) => (
              <tr key={`${err.path}-${idx}`}>
                <td className="error-path-cell">{err.path}</td>
                <td>{err.reason === "permission_denied" ? "无访问权限" : err.reason}</td>
                <td className="muted-cell">{err.detail}</td>
              </tr>
            ))}
            {filtered.length === 0 && (
              <tr>
                <td colSpan={3} className="table-empty">
                  {errors.length === 0 ? "所有已扫描路径均可正常访问" : "没有匹配的条目"}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      </div>
    </section>
  );
}
