import { useEffect, useRef, useState } from "react";

export type DisplayRole = "user" | "assistant" | "tool" | "error";

export interface DisplayMsg {
  role: DisplayRole;
  content: string;
}

interface Props {
  messages: DisplayMsg[];
  busy: boolean;
  typing: boolean;
  onSend: (text: string) => void;
  onOpenSettings: () => void;
}

function PeerAvatar() {
  return (
    <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[4px] bg-[#d6dee8] text-xs font-semibold text-[#5b6b7c] select-none">
      AI
    </div>
  );
}

function SelfAvatar() {
  return (
    <div className="flex h-8 w-8 shrink-0 items-center justify-center rounded-[4px] bg-[#c4ccd6] text-[#ffffff] select-none">
      <svg width="20" height="20" viewBox="0 0 24 24" fill="currentColor">
        <circle cx="12" cy="8" r="4" />
        <path d="M4 20c0-4 4-6.5 8-6.5s8 2.5 8 6.5v1H4v-1z" />
      </svg>
    </div>
  );
}

function GearIcon() {
  return (
    <svg width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
    </svg>
  );
}

function Bubble({ role, content }: { role: DisplayRole; content: string }) {
  if (role === "tool" || role === "error") {
    return (
      <div className="msg-in flex justify-center py-1.5 px-6">
        <span
          className={`max-w-full rounded px-2 py-0.5 text-center text-[11px] leading-relaxed break-words ${
            role === "tool"
              ? "bg-black/[0.06] text-[#8c8c8c]"
              : "bg-[#fde8e8] text-[#c0392b]"
          }`}
        >
          {content}
        </span>
      </div>
    );
  }

  if (role === "user") {
    return (
      <div className="msg-in flex justify-end items-start gap-2.5 px-4">
        <div className="relative max-w-[72%] rounded-[4px] bg-[#95ec69] px-3 py-2 text-[14px] leading-[1.5] text-[#111] shadow-[0_1px_1px_rgba(0,0,0,0.04)] whitespace-pre-wrap break-words">
          {content}
          <span
            className="absolute top-2.5 -right-[5px] h-0 w-0"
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
    <div className="msg-in flex justify-start items-start gap-2.5 px-4">
      <PeerAvatar />
      <div className="relative max-w-[72%] rounded-[4px] border border-[#e5e5e5] bg-white px-3 py-2 text-[14px] leading-[1.5] text-[#191919] whitespace-pre-wrap break-words">
        {content}
        <span
          className="absolute top-2.5 -left-[6px] h-0 w-0"
          style={{
            borderTop: "5px solid transparent",
            borderBottom: "5px solid transparent",
            borderLeft: "5px solid transparent",
            borderRight: "6px solid #e5e5e5",
          }}
        />
      </div>
    </div>
  );
}

export default function ChatView({ messages, busy, typing, onSend, onOpenSettings }: Props) {
  const [input, setInput] = useState("");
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
    ta.style.height = `${Math.min(Math.max(ta.scrollHeight, 22), 110)}px`;
  }, [input]);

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

  return (
    <div className="flex h-full flex-col bg-[#f5f5f5] text-[#191919]">
      {/* Top bar */}
      <header className="flex h-13 shrink-0 items-center justify-between border-b border-[#e5e5e5] bg-[#f7f7f7] px-4 py-2.5">
        <div className="min-w-0">
          <div className="text-[15px] font-medium text-[#191919]">
            {busy || typing ? "对方正在输入…" : "助手"}
          </div>
        </div>
        <button
          onClick={onOpenSettings}
          title="设置"
          aria-label="设置"
          className="flex h-8 w-8 items-center justify-center rounded-[4px] text-[#555] transition hover:bg-black/[0.06]"
        >
          <GearIcon />
        </button>
      </header>

      {/* Message list */}
      <main
        ref={scrollRef}
        className="slim-scroll flex-1 space-y-3 overflow-y-auto py-4"
      >
        {messages.length === 0 && (
          <div className="mt-20 text-center text-xs text-[#999]">
            暂无消息，在下方输入开始对话
          </div>
        )}

        {messages.map((m, i) => (
          <Bubble key={`${i}-${m.role}`} role={m.role} content={m.content} />
        ))}

        {typing && (
          <div className="msg-in flex items-start gap-2.5 px-4">
            <PeerAvatar />
            <div className="flex items-center gap-1 rounded-[4px] border border-[#e5e5e5] bg-white px-3.5 py-3">
              <span className="typing-dot h-1.5 w-1.5 rounded-full bg-[#9a9a9a]" />
              <span className="typing-dot h-1.5 w-1.5 rounded-full bg-[#9a9a9a]" />
              <span className="typing-dot h-1.5 w-1.5 rounded-full bg-[#9a9a9a]" />
            </div>
          </div>
        )}
      </main>

      {/* Bottom composer (classic IM layout) */}
      <footer className="flex shrink-0 flex-col border-t border-[#e5e5e5] bg-[#fafafa]">
        <textarea
          ref={taRef}
          value={input}
          onChange={(e) => setInput(e.target.value)}
          onKeyDown={onKeyDown}
          rows={2}
          className="slim-scroll mx-3 mt-2.5 resize-none bg-transparent text-[14px] leading-[1.5] text-[#191919] placeholder:text-[#b0b0b0] focus:outline-none"
          placeholder=""
        />
        <div className="flex items-center justify-end gap-3 px-3 pt-1 pb-2.5">
          <span className="text-[11px] text-[#999]">
            Enter 发送 / Shift+Enter 换行
          </span>
          <button
            onClick={handleSend}
            disabled={busy || !input.trim()}
            className="rounded-[4px] bg-[#07c160] px-4 py-1 text-[13px] text-white transition hover:bg-[#06ad56] disabled:bg-[#e5e5e5] disabled:text-[#b2b2b2]"
          >
            发送
          </button>
        </div>
      </footer>
    </div>
  );
}
