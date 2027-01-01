import { useEffect, useState } from "react";
import avatarUrl from "../assets/avatar.png";
import { clearChatHistory, getConfig, saveConfig } from "../lib/tauri";
import type { ConfigView } from "../types";

interface Props {
  searchOpen: boolean;
  onToggleSearch: () => void;
  searchQuery: string;
  onSearchChange: (q: string) => void;
  onCleared: () => void;
}

function PanelSwitch({
  on,
  onChange,
}: {
  on: boolean;
  onChange: (v: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      onClick={() => onChange(!on)}
      className="relative h-[21px] w-[38px] shrink-0 rounded-full transition"
      style={{ background: on ? "#07c160" : "var(--wx-send-idle-bg)" }}
    >
      <span
        className={`absolute top-[2.5px] left-[3px] h-4 w-4 rounded-full bg-white shadow transition-transform ${
          on ? "translate-x-[18px]" : "translate-x-0"
        }`}
      />
    </button>
  );
}

export default function ChatInfoPanel({
  searchOpen,
  onToggleSearch,
  searchQuery,
  onSearchChange,
  onCleared,
}: Props) {
  const [muted, setMuted] = useState(false);
  const [pinned, setPinned] = useState(() => localStorage.getItem("wx-pin-chat") === "1");
  const [confirmClear, setConfirmClear] = useState(false);
  const [cfgCache, setCfgCache] = useState<ConfigView | null>(null);
  const [clearing, setClearing] = useState(false);

  useEffect(() => {
    (async () => {
      try {
        const c = await getConfig();
        setCfgCache(c);
        setMuted(c.toast_enabled !== "1");
      } catch {
        /* ignore */
      }
    })();
  }, []);

  useEffect(() => {
    if (!confirmClear) return;
    const t = window.setTimeout(() => setConfirmClear(false), 3500);
    return () => window.clearTimeout(t);
  }, [confirmClear]);

  async function toggleMuted(v: boolean) {
    setMuted(v);
    try {
      const base: ConfigView =
        cfgCache ?? (await getConfig());
      const next: ConfigView = { ...base, toast_enabled: v ? "0" : "1" };
      await saveConfig(next);
      setCfgCache(next);
    } catch {
      setMuted(!v);
    }
  }

  function togglePin(v: boolean) {
    setPinned(v);
    localStorage.setItem("wx-pin-chat", v ? "1" : "0");
  }

  async function handleClear() {
    if (!confirmClear) {
      setConfirmClear(true);
      return;
    }
    setClearing(true);
    try {
      await clearChatHistory();
      onCleared();
    } finally {
      setClearing(false);
      setConfirmClear(false);
    }
  }

  return (
    <aside
      className="flex w-[256px] shrink-0 flex-col select-none"
      style={{ background: "var(--wx-list)" }}
    >
      {/* Top avatar section */}
      <div
        className="border-b px-5 pt-5 pb-4"
        style={{ borderColor: "var(--wx-border)" }}
      >
        <div className="flex items-start gap-5">
          <div className="flex w-12 flex-col items-center">
            <img
              src={avatarUrl}
              alt="对方头像"
              className="h-12 w-12 rounded-[5px] bg-white object-cover"
            />
            <span className="mt-1.5 max-w-[52px] truncate text-[11px] text-[var(--wx-muted)]">
              大肥鱼
            </span>
          </div>
          <div className="flex w-12 flex-col items-center">
            <div
              className="flex h-12 w-12 items-center justify-center rounded-[5px] border border-dashed"
              style={{ borderColor: "var(--wx-muted)" }}
            >
              <svg width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="var(--wx-muted)" strokeWidth="1.5" strokeLinecap="round">
                <line x1="12" y1="5" x2="12" y2="19" />
                <line x1="5" y1="12" x2="19" y2="12" />
              </svg>
            </div>
            <span className="mt-1.5 text-[11px] text-[var(--wx-muted)]">添加</span>
          </div>
        </div>
      </div>

      {/* Search row */}
      <button
        type="button"
        onClick={onToggleSearch}
        className="flex items-center justify-between border-b px-5 py-3.5 text-left text-[13px] text-[var(--wx-text)] hover:opacity-80"
        style={{ borderColor: "var(--wx-border)" }}
      >
        <span>查找聊天内容</span>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="var(--wx-muted)" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
          <polyline points="9 18 15 12 9 6" />
        </svg>
      </button>
      {searchOpen && (
        <div className="px-4 pt-3 pb-2">
          <input
            autoFocus
            value={searchQuery}
            onChange={(e) => onSearchChange(e.target.value)}
            placeholder="搜索聊天内容"
            className="w-full rounded-[4px] border px-2.5 py-1.5 text-xs text-[var(--wx-text)] placeholder:text-[var(--wx-muted)] focus:border-[#07c160]"
            style={{
              background: "var(--wx-input-bg)",
              borderColor: "var(--wx-input-border)",
            }}
          />
        </div>
      )}

      {/* Switches */}
      <div
        className="border-b px-5 pt-1 pb-2.5"
        style={{ borderColor: "var(--wx-border)" }}
      >
        <div className="flex items-center justify-between py-2.5">
          <span className="text-[13px] text-[var(--wx-text)]">消息免打扰</span>
          <PanelSwitch on={muted} onChange={(v) => void toggleMuted(v)} />
        </div>
        <div className="flex items-center justify-between py-2.5">
          <span className="text-[13px] text-[var(--wx-text)]">置顶聊天</span>
          <PanelSwitch on={pinned} onChange={togglePin} />
        </div>
      </div>

      {/* Clear history */}
      <div className="flex flex-col items-center pt-6">
        <button
          type="button"
          disabled={clearing}
          onClick={() => void handleClear()}
          className="rounded px-4 py-2 text-[13px] text-[#e64340] transition hover:bg-[#e64340]/10 disabled:opacity-50"
        >
          {clearing
            ? "清空中…"
            : confirmClear
            ? "再点一次确认清空（不可恢复）"
            : "清空聊天记录"}
        </button>
      </div>
    </aside>
  );
}
