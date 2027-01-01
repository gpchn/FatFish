import { useEffect, useRef, useState } from "react";
import FishAvatar from "./FishAvatar";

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

function GearIcon() {
  return (
    <svg width="19" height="19" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z" />
      <circle cx="12" cy="12" r="3" />
    </svg>
  );
}

function SendIcon() {
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M12 19V5" />
      <path d="m5 12 7-7 7 7" />
    </svg>
  );
}

function Bubble({ role, content, lastInGroup }: { role: DisplayRole; content: string; lastInGroup: boolean }) {
  if (role === "user") {
    return (
      <div className="msg-in flex justify-end pl-10">
        <div className="rounded-[18px] rounded-br-md bg-gradient-to-br from-teal-400 to-sky-500 px-3.5 py-2 text-[13.5px] leading-relaxed text-slate-950 shadow-lg shadow-teal-500/10 whitespace-pre-wrap break-words">
          {content}
        </div>
      </div>
    );
  }
  if (role === "assistant") {
    return (
      <div className="msg-in flex justify-start items-end gap-2.5 pr-8">
        <div className="w-7 shrink-0">
          {lastInGroup && (
            <FishAvatar size={28} className="drop-shadow-sm" />
          )}
        </div>
        <div className="rounded-[18px] rounded-bl-md border border-white/[0.06] bg-[#19273d]/95 px-3.5 py-2 text-[13.5px] leading-relaxed text-slate-100 shadow-sm whitespace-pre-wrap break-words">
          {content}
        </div>
      </div>
    );
  }
  return (
    <div className="msg-in flex justify-center py-1 px-4">
      <div
        className={`flex max-w-full items-start gap-1.5 rounded-full px-3 py-1 text-[11.5px] leading-relaxed break-all ${
          role === "tool"
            ? "border border-emerald-400/15 bg-emerald-500/[0.08] text-emerald-300"
            : "border border-rose-400/20 bg-rose-500/10 text-rose-200"
        }`}
      >
        <span className="shrink-0">{role === "tool" ? "⚙" : "⚠"}</span>
        <span className="whitespace-pre-wrap">{content}</span>
      </div>
    </div>
  );
}

export default function ChatView({ messages, busy, typing, onSend, onOpenSettings }: Props) {
  const [input, setInput] = useState("");
  const scrollRef = useRef<HTMLDivElement>(null);
  const taRef = useRef<HTMLTextAreaElement>(null);
  const [stickToBottom, setStickToBottom] = useState(true);

  useEffect(() => {
    const el = scrollRef.current;
    if (el && stickToBottom) el.scrollTop = el.scrollHeight;
  }, [messages, typing, stickToBottom]);

  useEffect(() => {
    const ta = taRef.current;
    if (!ta) return;
    ta.style.height = "auto";
    ta.style.height = `${Math.min(ta.scrollHeight, 120)}px`;
  }, [input]);

  function handleSend(text?: string) {
    const t = (text ?? input).trim();
    if (!t || busy) return;
    setInput("");
    setStickToBottom(true);
    onSend(t);
  }

  function onKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      handleSend();
    }
  }

  function onScroll() {
    const el = scrollRef.current;
    if (!el) return;
    setStickToBottom(el.scrollHeight - el.scrollTop - el.clientHeight < 60);
  }

  return (
    <div className="app-bg flex h-full flex-col text-slate-100">
      {/* Top bar */}
      <header className="glass flex items-center justify-between border-b border-white/[0.06] px-4 py-3">
        <div className="flex items-center gap-3">
          <div className="relative">
            <FishAvatar size={38} className="shadow-lg shadow-teal-500/20" />
            <span className="absolute -bottom-0.5 -right-0.5 h-3 w-3 rounded-full border-2 border-[#0f1928] bg-emerald-400" />
          </div>
          <div>
            <div className="text-[15px] font-semibold tracking-wide text-slate-50">
              大肥鱼
            </div>
            <div className="text-[11.5px] text-slate-400">
              {busy || typing ? (
                <span className="text-teal-300">正在输入…</span>
              ) : (
                "傲娇且在线"
              )}
            </div>
          </div>
        </div>
        <button
          onClick={onOpenSettings}
          title="设置"
          aria-label="设置"
          className="flex h-9 w-9 items-center justify-center rounded-xl border border-white/[0.06] bg-white/[0.04] text-slate-300 transition hover:bg-white/10 hover:text-white"
        >
          <GearIcon />
        </button>
      </header>

      {/* Messages */}
      <div className="relative flex-1 overflow-hidden">
        <main
          ref={scrollRef}
          onScroll={onScroll}
          className="slim-scroll h-full space-y-1.5 overflow-y-auto px-4 py-4"
        >
          {messages.length === 0 && (
            <div className="mt-16 flex flex-col items-center px-6 text-center">
              <FishAvatar size={64} className="mb-4 shadow-xl shadow-teal-500/15" />
              <div className="text-[15px] font-semibold text-slate-200">
                哼，终于知道来找本鱼了？
              </div>
              <p className="mt-1.5 text-xs leading-relaxed text-slate-400">
                记得先在右上角设置里填好聊天模型和记忆 Embedding 哦
              </p>
              <button
                onClick={() => handleSend("在吗，大肥鱼？")}
                disabled={busy}
                className="mt-5 rounded-full border border-teal-400/25 bg-teal-400/[0.07] px-4 py-1.5 text-xs text-teal-200 transition hover:bg-teal-400/15 disabled:opacity-40"
              >
                跟它打个招呼 →
              </button>
            </div>
          )}

          {messages.map((m, i) => {
            const next = messages[i + 1];
            const lastInGroup =
              m.role !== "assistant" || !next || next.role !== "assistant";
            return (
              <Bubble
                key={`${i}-${m.role}`}
                role={m.role}
                content={m.content}
                lastInGroup={lastInGroup}
              />
            );
          })}

          {typing && (
            <div className="msg-in flex items-end gap-2.5 pr-8">
              <FishAvatar size={28} />
              <div className="flex items-center gap-1.5 rounded-[18px] rounded-bl-md border border-white/[0.06] bg-[#19273d] px-4 py-3">
                <span className="typing-dot h-1.5 w-1.5 rounded-full bg-teal-300" />
                <span className="typing-dot h-1.5 w-1.5 rounded-full bg-teal-300" />
                <span className="typing-dot h-1.5 w-1.5 rounded-full bg-teal-300" />
              </div>
            </div>
          )}
        </main>

        {!stickToBottom && (
          <button
            onClick={() => {
              setStickToBottom(true);
              const el = scrollRef.current;
              if (el) el.scrollTop = el.scrollHeight;
            }}
            className="glass absolute bottom-3 left-1/2 -translate-x-1/2 rounded-full border border-teal-400/30 px-3 py-1 text-xs text-teal-200 shadow-lg"
          >
            ↓ 回到最新
          </button>
        )}
      </div>

      {/* Composer */}
      <footer className="glass border-t border-white/[0.06] px-3.5 pt-3 pb-2.5">
        <div className="flex items-end gap-2 rounded-2xl border border-white/[0.08] bg-[#121d30]/90 p-2 focus-within:border-teal-400/40 focus-within:ring-2 focus-within:ring-teal-400/10 transition">
          <textarea
            ref={taRef}
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={onKeyDown}
            placeholder="跟大肥鱼说点什么…"
            rows={1}
            className="slim-scroll max-h-[120px] flex-1 resize-none bg-transparent px-2 py-1.5 text-[13.5px] leading-relaxed text-slate-100 placeholder:text-slate-500 focus:outline-none"
          />
          <button
            onClick={() => handleSend()}
            disabled={busy || !input.trim()}
            title="发送"
            aria-label="发送"
            className="flex h-9 w-9 shrink-0 items-center justify-center rounded-xl bg-gradient-to-br from-teal-400 to-sky-500 text-slate-950 shadow-md shadow-teal-500/20 transition hover:brightness-110 disabled:opacity-30 disabled:shadow-none"
          >
            <SendIcon />
          </button>
        </div>
        <div className="mt-1.5 text-center text-[10.5px] text-slate-500">
          Enter 发送 · Shift+Enter 换行 · 关窗后鱼仍在托盘里陪你
        </div>
      </footer>
    </div>
  );
}
