import { useEffect, useMemo, useRef, useState } from "react";
import avatarUrl from "../assets/avatar.png";

export type DisplayRole = "user" | "assistant" | "tool" | "error";

export interface DisplayMsg {
  role: DisplayRole;
  content: string;
  ts?: number;
}

interface Props {
  messages: DisplayMsg[];
  busy: boolean;
  typing: boolean;
  onSend: (text: string) => void;
  onOpenSettings: () => void;
}

const ICON_STROKE = 1.7;

function SelfAvatar() {
  return (
    <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[4px] bg-[#b7c3d0] text-white select-none">
      <svg width="22" height="22" viewBox="0 0 24 24" fill="currentColor">
        <circle cx="12" cy="8" r="4" />
        <path d="M4 20c0-4 4-6.5 8-6.5s8 2.5 8 6.5v1H4v-1z" />
      </svg>
    </div>
  );
}

function RailIcon({
  active,
  onClick,
  label,
  children,
}: {
  active?: boolean;
  onClick?: () => void;
  label: string;
  children: React.ReactNode;
}) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={label}
      aria-label={label}
      className={`relative flex h-10 w-10 items-center justify-center rounded-lg transition ${
        active
          ? "bg-black/[0.08] text-[#07c160]"
          : "text-[#555] hover:bg-black/[0.05] hover:text-[#333]"
      }`}
    >
      {children}
    </button>
  );
}

function Bubble({ role, content }: { role: DisplayRole; content: string }) {
  if (role === "tool" || role === "error") {
    return (
      <div className="flex justify-center py-1 px-8">
        <span
          className={`max-w-full rounded px-2 py-0.5 text-center text-[11px] leading-relaxed break-words ${
            role === "tool"
              ? "bg-black/[0.06] text-[#999]"
              : "bg-[#fdecec] text-[#d14343]"
          }`}
        >
          {content}
        </span>
      </div>
    );
  }

  if (role === "user") {
    return (
      <div className="flex items-start justify-end gap-3 px-5">
        <div className="relative max-w-[68%] rounded-[4px] bg-[#95ec69] px-3 py-2 text-[14px] leading-[1.55] text-[#111] whitespace-pre-wrap break-words">
          {content}
          <span
            className="absolute top-3 -right-[6px] h-0 w-0"
            style={{
              borderTop: "5px solid transparent",
              borderBottom: "5px solid transparent",
              borderLeft: "6px solid #95ec69",
            }}
          />
        </div>
        <SelfAvatar />
      </div>
    );
  }

  return (
    <div className="flex items-start justify-start gap-3 px-5">
      <img
        src={avatarUrl}
        alt="对方头像"
        draggable={false}
        className="h-9 w-9 shrink-0 rounded-[4px] bg-white object-cover select-none"
      />
      <div className="relative max-w-[68%] rounded-[4px] border border-[#e6e6e6] bg-white px-3 py-2 text-[14px] leading-[1.55] text-[#191919] whitespace-pre-wrap break-words">
        {content}
        <span
          className="absolute top-3 -left-[6px] h-0 w-0"
          style={{
            borderTop: "5px solid transparent",
            borderBottom: "5px solid transparent",
            borderRight: "6px solid #ffffff",
          }}
        />
      </div>
    </div>
  );
}

function fmtTime(ts?: number): string {
  if (!ts) return "";
  const d = new Date(ts);
  const now = new Date();
  const hh = String(d.getHours()).padStart(2, "0");
  const mm = String(d.getMinutes()).padStart(2, "0");
  if (d.toDateString() === now.toDateString()) return `${hh}:${mm}`;
  return `${d.getMonth() + 1}月${d.getDate()}日 ${hh}:${mm}`;
}

function fmtSessionTime(ts?: number): string {
  if (!ts) return "";
  const d = new Date(ts);
  const now = new Date();
  if (d.toDateString() === now.toDateString()) {
    return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  }
  return `${d.getMonth() + 1}/${d.getDate()}`;
}

export default function ChatView({ messages, busy, typing, onSend, onOpenSettings }: Props) {
  const [input, setInput] = useState("");
  const [query, setQuery] = useState("");
  const scrollRef = useRef<HTMLDivElement>(null);
  const taRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messages, typing]);

  useEffect(() => {
    const ta = taRef.current;
    if (!ta) return;
    ta.style.height = "auto";
    ta.style.height = `${Math.min(Math.max(ta.scrollHeight, 22), 120)}px`;
  }, [input]);

  const lastMsg = messages.length > 0 ? messages[messages.length - 1] : undefined;
  const preview = useMemo(() => {
    if (!lastMsg) return "开始聊天吧";
    return lastMsg.content.replace(/\s+/g, " ").slice(0, 24);
  }, [lastMsg]);

  const timeDividers = useMemo(() => {
    const show = new Set<number>();
    let prev: number | undefined;
    messages.forEach((m, i) => {
      if (!m.ts) return;
      if (prev === undefined || m.ts - prev > 5 * 60 * 1000) show.add(i);
      prev = m.ts;
    });
    return show;
  }, [messages]);

  function handleSend() {
    const t = input.trim();
    if (!t || busy) return;
    setInput("");
    onSend(t);
  }

  function onKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      handleSend();
    }
  }

  const showSession = query.trim() === "" || "助手".includes(query.trim());

  return (
    <div className="flex h-full w-full overflow-hidden bg-white text-[#191919]">
      {/* 1. Far-left narrow rail */}
      <aside className="flex w-14 shrink-0 flex-col items-center justify-between border-r border-[#dadada] bg-[#e8e8e8] py-4 select-none">
        <div className="flex flex-col items-center gap-3">
          <img
            src={avatarUrl}
            alt="头像"
            className="h-9 w-9 rounded-[5px] object-cover"
          />
          <div className="mt-2 flex flex-col items-center gap-1.5">
            <RailIcon active label="聊天">
              <svg width="23" height="23" viewBox="0 0 24 24" fill="currentColor">
                <path d="M12 3C6.48 3 2 6.64 2 11.1c0 2.4 1.24 4.54 3.2 5.96L4.5 20.5l3.6-1.8c1.2.33 2.5.5 3.9.5 5.52 0 10-3.64 10-8.1S17.52 3 12 3z" opacity="0.9" />
              </svg>
            </RailIcon>
            <RailIcon label="通讯录">
              <svg width="21" height="21" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={ICON_STROKE} strokeLinecap="round" strokeLinejoin="round">
                <path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2" />
                <circle cx="9" cy="7" r="4" />
                <path d="M19 8v6M22 11h-6" />
              </svg>
            </RailIcon>
          </div>
        </div>
        <div className="flex flex-col items-center gap-1">
          <RailIcon onClick={onOpenSettings} label="设置">
            <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={ICON_STROKE} strokeLinecap="round" strokeLinejoin="round">
              <circle cx="12" cy="12" r="3" />
              <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
            </svg>
          </RailIcon>
        </div>
      </aside>

      {/* 2. Session list column */}
      <aside className="flex w-[236px] shrink-0 flex-col border-r border-[#dadada] bg-[#f0f0f0] select-none">
        <div className="px-3 pt-3.5 pb-2.5">
          <div className="flex h-8 items-center gap-1.5 rounded-[4px] border border-[#e0e0e0] bg-white px-2.5 text-xs text-[#999]">
            <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round">
              <circle cx="11" cy="11" r="8" />
              <path d="m21 21-4.3-4.3" />
            </svg>
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="搜索"
              className="w-full bg-transparent text-[13px] text-[#333] placeholder:text-[#999] focus:outline-none"
            />
          </div>
        </div>

        <div className="flex-1 overflow-y-auto slim-scroll">
          {showSession && (
            <div className="flex cursor-default items-center gap-3 bg-[#cfcfcf] px-3 py-2.5">
              <img
                src={avatarUrl}
                alt="会话头像"
                className="h-10 w-10 shrink-0 rounded-[4px] bg-white object-cover"
              />
              <div className="min-w-0 flex-1">
                <div className="flex items-baseline justify-between gap-2">
                  <span className="truncate text-[14px] font-normal text-[#191919]">
                    {typing ? "正在输入…" : "助手"}
                  </span>
                  {lastMsg?.ts && (
                    <span className="shrink-0 text-[11px] text-[#999]">
                      {fmtSessionTime(lastMsg.ts)}
                    </span>
                  )}
                </div>
                <div className="mt-0.5 truncate text-[12px] text-[#8c8c8c]">
                  {typing ? "对方正在输入…" : preview}
                </div>
              </div>
            </div>
          )}
        </div>
      </aside>

      {/* 3. Main chat pane */}
      <div className="flex min-w-0 flex-1 flex-col bg-[#f5f5f5]">
        <header className="flex h-[52px] shrink-0 items-center justify-between border-b border-[#e5e5e5] bg-[#f7f7f7] px-5">
          <span className="text-[15px] font-medium text-[#191919]">
            {typing ? "对方正在输入…" : "助手"}
          </span>
          <button
            type="button"
            onClick={onOpenSettings}
            title="聊天信息 / 设置"
            aria-label="聊天信息"
            className="flex h-8 w-9 items-center justify-center rounded-[4px] text-[#555] tracking-widest text-base font-bold hover:bg-black/[0.05]"
          >
            ···
          </button>
        </header>

        <main ref={scrollRef} className="slim-scroll flex-1 space-y-3.5 overflow-y-auto py-4">
          {messages.length === 0 && (
            <div className="mt-24 text-center text-xs text-[#b2b2b2]">开始聊天吧</div>
          )}

          {messages.map((m, i) => (
            <div key={`${i}-${m.role}`} className="space-y-3.5">
              {timeDividers.has(i) && (
                <div className="text-center text-[12px] text-[#b2b2b2]">{fmtTime(m.ts)}</div>
              )}
              <Bubble role={m.role} content={m.content} />
            </div>
          ))}
        </main>

        {/* Bottom composer with icon toolbar */}
        <footer className="flex h-[150px] shrink-0 flex-col border-t border-[#e5e5e5] bg-[#f7f7f7]">
          <div className="flex items-center gap-1 px-4 pt-2 text-[#666]">
            <button type="button" title="表情" className="flex h-7 w-7 items-center justify-center rounded hover:bg-black/[0.05]">
              <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={ICON_STROKE} strokeLinecap="round" strokeLinejoin="round">
                <circle cx="12" cy="12" r="9.5" />
                <path d="M8.5 14.5s1.2 1.5 3.5 1.5 3.5-1.5 3.5-1.5" />
                <line x1="9" y1="9.5" x2="9.01" y2="9.5" strokeWidth="2.4" />
                <line x1="15" y1="9.5" x2="15.01" y2="9.5" strokeWidth="2.4" />
              </svg>
            </button>
            <button type="button" title="文件" className="flex h-7 w-7 items-center justify-center rounded hover:bg-black/[0.05]">
              <svg width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={ICON_STROKE} strokeLinecap="round" strokeLinejoin="round">
                <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7z" />
              </svg>
            </button>
            <button type="button" title="截图" className="flex h-7 w-7 items-center justify-center rounded hover:bg-black/[0.05]">
              <svg width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={ICON_STROKE} strokeLinecap="round" strokeLinejoin="round">
                <circle cx="6" cy="6" r="3" />
                <circle cx="6" cy="18" r="3" />
                <line x1="20" y1="4" x2="8.12" y2="15.88" />
                <line x1="14.47" y1="14.48" x2="20" y2="20" />
                <line x1="8.12" y1="8.12" x2="12" y2="12" />
              </svg>
            </button>
          </div>

          <textarea
            ref={taRef}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={onKeyDown}
            rows={2}
            className="slim-scroll mx-5 mt-1 flex-1 resize-none bg-transparent text-[14px] leading-[1.5] text-[#191919] focus:outline-none"
          />

          <div className="flex items-center justify-between px-4 pb-3">
            <span className="text-[11px] text-[#b2b2b2]">Enter 发送 / Shift+Enter 换行</span>
            <div className="flex items-stretch overflow-hidden rounded-[4px]">
              <button
                onClick={handleSend}
                disabled={busy || !input.trim()}
                className="bg-[#07c160] px-4 py-1.5 text-[13px] text-white transition hover:bg-[#06ad56] disabled:bg-[#e5e5e5] disabled:text-[#b2b2b2]"
              >
                发送
              </button>
              <span
                className={`flex items-center border-l px-1.5 text-[10px] ${
                  busy || !input.trim()
                    ? "border-[#d9d9d9] bg-[#e5e5e5] text-[#b2b2b2]"
                    : "border-[#06ad56] bg-[#07c160] text-white"
                }`}
              >
                ▾
              </span>
            </div>
          </div>
        </footer>
      </div>
    </div>
  );
}
