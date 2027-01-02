import { useEffect, useMemo, useRef, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { clearLogs, exportLogs, getLogs } from "../lib/tauri";

export interface LogEntry {
  id: number;
  ts: number;
  level: string;
  category: string;
  summary: string;
  detail: string;
}

const FILTERS = ["全部", "判断", "工具", "模型", "自主生活", "记忆", "聊天", "提醒"] as const;

function fmtClock(ts: number): string {
  const d = new Date(ts);
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}:${String(d.getSeconds()).padStart(2, "0")}`;
}

export default function LogViewer() {
  const [logs, setLogs] = useState<LogEntry[]>([]);
  const [filter, setFilter] = useState<string>("全部");
  const [onlyError, setOnlyError] = useState(false);
  const [autoScroll, setAutoScroll] = useState(true);
  const [expanded, setExpanded] = useState<Set<number>>(new Set());
  const [note, setNote] = useState<string>("");
  const scrollRef = useRef<HTMLDivElement>(null);
  const nearBottomRef = useRef(true);

  useEffect(() => {
    let cancelled = false;
    let unlisten: (() => void) | undefined;
    (async () => {
      const u = await listen<LogEntry>("log:new", (ev) => {
        if (cancelled) return;
        const entry = ev.payload;
        setLogs((prev) => {
          if (prev.some((x) => x.id === entry.id)) return prev;
          const next = [...prev, entry];
          return next.length > 800 ? next.slice(next.length - 800) : next;
        });
      });
      if (cancelled) {
        u();
        return;
      }
      unlisten = u;
      try {
        const initial = await getLogs(400);
        if (cancelled) return;
        setLogs((prev) => {
          const byId = new Map<number, LogEntry>();
          for (const e of initial) byId.set(e.id, e);
          for (const e of prev) byId.set(e.id, e);
          return [...byId.values()].sort((a, b) => a.id - b.id).slice(-800);
        });
      } catch {
        /* ignore */
      }
    })();
    return () => {
      cancelled = true;
      if (unlisten) unlisten();
    };
  }, []);

  const visible = useMemo(
    () =>
      logs.filter((l) => {
        if (onlyError && l.level !== "error") return false;
        if (filter !== "全部" && l.category !== filter) return false;
        return true;
      }),
    [logs, filter, onlyError]
  );

  useEffect(() => {
    const el = scrollRef.current;
    if (el && autoScroll && nearBottomRef.current) {
      el.scrollTop = el.scrollHeight;
    }
  }, [visible.length, autoScroll]);

  function onScroll() {
    const el = scrollRef.current;
    if (!el) return;
    nearBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 50;
  }

  function toggleExpand(id: number) {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  async function handleClear() {
    try {
      await clearLogs();
      setLogs([]);
    } catch {
      /* ignore */
    }
  }

  async function handleExport() {
    try {
      const msg = await exportLogs();
      setNote(msg);
      window.setTimeout(() => setNote(""), 8000);
    } catch (e) {
      setNote(String(e));
    }
  }

  const tagStyle = (category: string, level: string) => {
    if (level === "error") return "text-[#e64340] bg-[#e64340]/10";
    switch (category) {
      case "工具":
        return "text-[#38bdf8] bg-[#38bdf8]/10";
      case "模型":
        return "text-[#a78bfa] bg-[#a78bfa]/10";
      case "自主生活":
        return "text-[#07c160] bg-[#07c160]/12";
      case "记忆":
        return "text-[#f59e0b] bg-[#f59e0b]/10";
      default:
        return "text-[var(--wx-subtext)] bg-[var(--wx-pill)]";
    }
  };

  return (
    <div className="flex h-full flex-col" style={{ background: "var(--wx-chat)" }}>
      {/* Toolbar */}
      <div className="space-y-2 border-b px-4 py-3" style={{ borderColor: "var(--wx-border)" }}>
        <div className="flex flex-wrap items-center gap-1.5">
          {FILTERS.map((f) => {
            const active = filter === f && !onlyError;
            return (
              <button
                key={f}
                type="button"
                onClick={() => {
                  setFilter(f);
                  setOnlyError(false);
                }}
                className={`rounded px-2 py-1 text-[11.5px] transition ${
                  active ? "bg-[#07c160] text-white" : "text-[var(--wx-subtext)] hover:opacity-80"
                }`}
                style={active ? undefined : { background: "var(--wx-pill)" }}
              >
                {f}
              </button>
            );
          })}
          <button
            type="button"
            onClick={() => setOnlyError((v) => !v)}
            className={`rounded px-2 py-1 text-[11.5px] transition ${
              onlyError ? "bg-[#e64340] text-white" : "text-[#e64340] bg-[#e64340]/10"
            }`}
          >
            仅错误
          </button>
        </div>

        <div className="flex items-center justify-between gap-2 text-xs">
          <div className="flex items-center gap-3 text-[var(--wx-muted)]">
            <label className="flex cursor-pointer items-center gap-1.5">
              <input
                type="checkbox"
                checked={autoScroll}
                onChange={(e) => setAutoScroll(e.target.checked)}
                className="accent-[#07c160]"
              />
              自动滚到底部
            </label>
            <span>共 {visible.length} 条</span>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => void handleClear()}
              className="rounded px-2 py-1 text-[11.5px] text-[var(--wx-subtext)] hover:opacity-80"
              style={{ background: "var(--wx-pill)" }}
            >
              清空显示
            </button>
            <button
              type="button"
              onClick={() => void handleExport()}
              className="rounded bg-[#07c160] px-2.5 py-1 text-[11.5px] text-white hover:opacity-90"
            >
              导出到文件
            </button>
          </div>
        </div>

        {note && (
          <div className="text-[11px] leading-snug break-all text-[#07c160]">{note}</div>
        )}
        <div className="text-[10.5px] text-[var(--wx-muted)]">
          点击行展开详情 · 落盘 data\logs.jsonl
        </div>
      </div>

      {/* Log list */}
      <div
        ref={scrollRef}
        onScroll={onScroll}
        className="slim-scroll flex-1 space-y-1 overflow-y-auto px-3 py-2.5 font-mono text-[11.5px]"
      >
        {visible.length === 0 && (
          <div className="py-16 text-center font-sans text-xs text-[var(--wx-muted)]">
            暂无日志
          </div>
        )}
        {visible.map((l) => {
          const open = expanded.has(l.id);
          return (
            <div
              key={l.id}
              onClick={() => toggleExpand(l.id)}
              className="cursor-pointer rounded px-2 py-1.5 hover:opacity-90"
              style={{ background: open ? "var(--wx-pill)" : "transparent" }}
            >
              <div className="flex items-start gap-2">
                <span className="shrink-0 text-[var(--wx-muted)]">{fmtClock(l.ts)}</span>
                <span className={`shrink-0 rounded px-1.5 py-0 text-[10.5px] ${tagStyle(l.category, l.level)}`}>
                  {l.category}
                </span>
                <span
                  className={`min-w-0 flex-1 font-sans text-[12px] leading-snug break-words ${
                    l.level === "error"
                      ? "text-[#e64340]"
                      : "text-[var(--wx-text)]"
                  }`}
                >
                  {open ? l.summary : l.summary.length > 60 ? `${l.summary.slice(0, 60)}…` : l.summary}
                </span>
                <span className="shrink-0 text-[10px] text-[var(--wx-muted)]">{open ? "▲" : "▼"}</span>
              </div>
              {open && l.detail && (
                <pre
                  className="mt-2 whitespace-pre-wrap break-all rounded p-2 text-[11px] leading-relaxed font-sans text-[var(--wx-subtext)]"
                  style={{ background: "var(--wx-chat)" }}
                >
                  {l.detail}
                </pre>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
