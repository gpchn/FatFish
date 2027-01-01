import { useEffect, useRef, useState } from "react";
import SettingsView from "./components/SettingsView";
import {
  listenBubble,
  listenAction,
  listenError,
  listenTyping,
  listenDone,
  sendMessage,
  listMessages,
  notifyWindowFocused,
} from "./lib/tauri";
import type { MessageRow } from "./types";

type DisplayRole = "user" | "assistant" | "tool" | "error";

interface DisplayMsg {
  role: DisplayRole;
  content: string;
}

function Bubble({ role, content }: { role: DisplayRole; content: string }) {
  if (role === "user") {
    return (
      <div className="flex justify-end">
        <div className="max-w-[80%] rounded-2xl rounded-br-sm bg-blue-600/80 px-3 py-2 text-sm whitespace-pre-wrap text-slate-50">
          {content}
        </div>
      </div>
    );
  }
  return (
    <div className="flex justify-start">
      <div className="flex max-w-[85%] items-end gap-2">
        <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-gradient-to-br from-cyan-400 to-blue-500 text-xs">
          🐟
        </span>
        <div className="rounded-2xl rounded-bl-sm bg-slate-700/70 px-3 py-2 text-sm whitespace-pre-wrap text-slate-100">
          {content}
        </div>
      </div>
    </div>
  );
}

function Chip({ role, content }: { role: DisplayRole; content: string }) {
  return (
    <div className="flex justify-center py-1">
      <div
        className={`rounded-full px-3 py-1 text-xs ${
          role === "tool"
            ? "bg-emerald-900/40 text-emerald-300"
            : "bg-rose-900/40 text-rose-300"
        }`}
      >
        {role === "tool" ? "⚙ " : "⚠ "}
        {content}
      </div>
    </div>
  );
}

function TypingDots() {
  return (
    <div className="flex justify-start">
      <div className="flex items-end gap-2">
        <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-gradient-to-br from-cyan-400 to-blue-500 text-xs">
          🐟
        </span>
        <div className="flex items-center gap-1 rounded-2xl rounded-bl-sm bg-slate-700/70 px-3 py-2.5">
          <span className="typing-dot inline-block h-1.5 w-1.5 rounded-full bg-slate-300" />
          <span className="typing-dot inline-block h-1.5 w-1.5 rounded-full bg-slate-300" />
          <span className="typing-dot inline-block h-1.5 w-1.5 rounded-full bg-slate-300" />
        </div>
      </div>
    </div>
  );
}

function GearIcon() {
  return (
    <svg
      width="20"
      height="20"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="2"
      strokeLinecap="round"
      strokeLinejoin="round"
      aria-hidden="true"
    >
      <circle cx="12" cy="12" r="3" />
      <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.01a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51h.01a1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.01a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z" />
    </svg>
  );
}

export default function App() {
  const [view, setView] = useState<"chat" | "settings">("chat");
  const [settingsKey, setSettingsKey] = useState(0);
  const [messages, setMessages] = useState<DisplayMsg[]>([]);
  const [input, setInput] = useState("");
  const [busy, setBusy] = useState(false);
  const [typing, setTyping] = useState(false);
  const scrollRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let cancelled = false;
    const unsubs: Array<() => void> = [];

    (async () => {
      let initial: MessageRow[] = [];
      try {
        initial = await listMessages(500);
      } catch {
        initial = [];
      }
      if (cancelled) return;
      setMessages(
        initial.map((r) => ({
          role: r.role as DisplayRole,
          content: r.content,
        }))
      );

      const regTyping = await listenTyping((e) => {
        if (!cancelled) setTyping(e.typing);
      });
      const regBubble = await listenBubble((e) => {
        if (cancelled) return;
        setTyping(false);
        setMessages((ms) => [...ms, { role: "assistant", content: e.text }]);
      });
      const regAction = await listenAction((e) => {
        if (!cancelled)
          setMessages((ms) => [...ms, { role: "tool", content: e.text }]);
      });
      const regError = await listenError((e) => {
        if (!cancelled)
          setMessages((ms) => [...ms, { role: "error", content: e.message }]);
      });
      const regDone = await listenDone(() => {
        if (cancelled) return;
        setTyping(false);
        setBusy(false);
      });
      unsubs.push(regTyping, regBubble, regAction, regError, regDone);
    })();

    return () => {
      cancelled = true;
      unsubs.forEach((f) => f());
    };
  }, []);

  useEffect(() => {
    const onFocus = () => {
      notifyWindowFocused().catch(() => {});
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  useEffect(() => {
    const el = scrollRef.current;
    if (el) el.scrollTop = el.scrollHeight;
  }, [messages, typing]);

  const handleSend = async () => {
    const text = input.trim();
    if (!text || busy) return;
    setInput("");
    setBusy(true);
    setMessages((ms) => [...ms, { role: "user", content: text }]);
    try {
      await sendMessage(text);
      // done is signaled via chat:done event
    } catch (e) {
      setMessages((ms) => [...ms, { role: "error", content: String(e) }]);
      setBusy(false);
      setTyping(false);
    }
  };

  function onKeyDown(e: React.KeyboardEvent<HTMLTextAreaElement>) {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      void handleSend();
    }
  }

  if (view === "settings") {
    return (
      <SettingsView
        key={settingsKey}
        onBack={() => setView("chat")}
        onSaved={() => setView("chat")}
      />
    );
  }

  return (
    <div className="flex h-full flex-col bg-[#0b1928] text-slate-100">
      <header className="flex items-center justify-between border-b border-slate-800 bg-slate-900/60 px-4 py-3">
        <div className="flex items-center gap-2">
          <span className="flex h-9 w-9 items-center justify-center rounded-full bg-gradient-to-br from-cyan-400 to-blue-500 text-lg shadow-md shadow-cyan-500/20">
            🐟
          </span>
          <div className="flex flex-col">
            <span className="text-base font-bold tracking-wide">大肥鱼</span>
            <span className="text-[11px] text-slate-400">
              {busy || typing ? "正在输入…" : "在线"}
            </span>
          </div>
        </div>
        <button
          onClick={() => {
            setSettingsKey((k) => k + 1);
            setView("settings");
          }}
          aria-label="设置"
          title="设置"
          className="flex h-9 w-9 items-center justify-center rounded-full text-slate-400 transition hover:bg-slate-700/50 hover:text-slate-100"
        >
          <GearIcon />
        </button>
      </header>

      <main
        ref={scrollRef}
        className="chat-scroll flex-1 space-y-2 overflow-y-auto px-4 py-4"
      >
        {messages.map((m, i) => {
          const key = `m-${i}-${m.role}`;
          if (m.role === "tool" || m.role === "error")
            return <Chip key={key} role={m.role} content={m.content} />;
          return <Bubble key={key} role={m.role} content={m.content} />;
        })}
        {typing && <TypingDots />}
      </main>

      <footer className="border-t border-slate-800 bg-slate-900/60 p-3">
        <div className="flex items-end gap-2">
          <textarea
            value={input}
            onChange={(e) => setInput(e.target.value)}
            onKeyDown={onKeyDown}
            placeholder="说点什么…"
            rows={1}
            className="flex-1 resize-none rounded-2xl border border-slate-700/60 bg-slate-800/80 px-4 py-2.5 text-sm text-slate-100 placeholder:text-slate-500 focus:outline-none focus:ring-2 focus:ring-cyan-500/40"
          />
          <button
            onClick={() => void handleSend()}
            disabled={busy || !input.trim()}
            className="rounded-2xl bg-cyan-500 px-4 py-2.5 text-sm font-medium text-slate-900 transition hover:bg-cyan-400 disabled:cursor-not-allowed disabled:opacity-40"
          >
            发送
          </button>
        </div>
      </footer>
    </div>
  );
}
