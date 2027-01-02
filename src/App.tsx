import { useCallback, useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import ChatView from "./components/ChatView";
import type { DisplayMsg, DisplayRole, ThemeMode } from "./components/ChatView";
import SettingsView from "./components/SettingsView";
import {
  listenBubble,
  listenAction,
  listenError,
  listenDone,
  listenTurnStart,
  sendMessage,
  listMessages,
  notifyWindowFocused,
  notifyTyping,
  openSettingsWindow,
  handleWindowDragMouseDown,
} from "./lib/tauri";
import type { MessageRow } from "./types";
import { interBubbleGapMs, reactionDelayMs, typingDurationMs } from "./lib/timing";

interface QueuedItem {
  role: DisplayRole;
  content: string;
}

const IS_SETTINGS_WINDOW =
  new URLSearchParams(window.location.search).get("window") === "settings";

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

function useThemeSync() {
  const [theme, setTheme] = useState<ThemeMode>(() =>
    localStorage.getItem("wx-theme") === "light" ? "light" : "dark"
  );
  useEffect(() => {
    const sync = () =>
      setTheme(localStorage.getItem("wx-theme") === "light" ? "light" : "dark");
    window.addEventListener("storage", sync);
    window.addEventListener("focus", sync);
    const timer = window.setInterval(sync, 1500);
    return () => {
      window.removeEventListener("storage", sync);
      window.removeEventListener("focus", sync);
      window.clearInterval(timer);
    };
  }, []);
  return theme;
}

function SettingsWindowRoot() {
  const theme = useThemeSync();
  const win = getCurrentWindow();
  return (
    <div className={`flex h-full flex-col ${theme === "dark" ? "wx-dark" : "wx-light"}`}>
      <div
        onMouseDown={handleWindowDragMouseDown}
        className="flex h-8 shrink-0 items-center justify-end pr-2 select-none"
        style={{ background: "var(--wx-chat)" }}
      >
        <button
          type="button"
          onClick={() => void win.hide()}
          title="关闭"
          aria-label="关闭"
          className="flex h-7 w-8 items-center justify-center rounded text-[var(--wx-icon)] transition hover:bg-black/20 hover:text-[var(--wx-text)]"
        >
          <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round">
            <line x1="5" y1="5" x2="19" y2="19" />
            <line x1="19" y1="5" x2="5" y2="19" />
          </svg>
        </button>
      </div>
      <div className="min-h-0 flex-1">
        <SettingsView onBack={() => void win.hide()} />
      </div>
    </div>
  );
}

export default function App() {
  const [messages, setMessages] = useState<DisplayMsg[]>([]);
  const [typing, setTyping] = useState(false);
  const theme = useThemeSync();

  const [themeLocal, setThemeLocal] = useState<ThemeMode>(theme);
  useEffect(() => setThemeLocal(theme), [theme]);

  const queueRef = useRef<QueuedItem[]>([]);
  const doneRef = useRef(false);
  const runningTurnRef = useRef(false);
  const busyRef = useRef(false);
  const inFlightRef = useRef<{ item: QueuedItem; startMs: number; durMs: number } | null>(null);
  const typingRef = useRef(false);
  const typingStartedAtRef = useRef(0);
  const reactionEndsAtRef = useRef(0);

  // turn_id based correlation: bubbles/done older than minLiveTurnId are ignored.
  const curTurnIdRef = useRef(0);
  const minLiveTurnIdRef = useRef(0);

  const toggleTheme = useCallback(() => {
    setThemeLocal((t) => {
      const next = t === "dark" ? "light" : "dark";
      localStorage.setItem("wx-theme", next);
      return next;
    });
  }, []);

  const setTypingSafe = useCallback((v: boolean) => {
    if (typingRef.current !== v) {
      typingRef.current = v;
      setTyping(v);
    }
  }, []);

  const pump = useCallback(() => {
    if (runningTurnRef.current) return;
    runningTurnRef.current = true;
    (async () => {
      try {
        while (true) {
          const item = queueRef.current[0];
          if (!item) {
            if (doneRef.current) {
              reactionEndsAtRef.current = 0;
              typingStartedAtRef.current = 0;
              setTypingSafe(false);
              busyRef.current = false;
              doneRef.current = false;
              break;
            }
            // Reading pause is over: show "typing" while the model is still generating.
            if (
              !typingRef.current &&
              typingStartedAtRef.current === 0 &&
              reactionEndsAtRef.current > 0 &&
              Date.now() >= reactionEndsAtRef.current
            ) {
              reactionEndsAtRef.current = 0;
              typingStartedAtRef.current = Date.now();
              setTypingSafe(true);
            }
            await sleep(60);
            continue;
          }

          if (item.role !== "assistant") {
            queueRef.current.shift();
            setMessages((ms) => [...ms, { role: item.role, content: item.content, ts: Date.now() }]);
            continue;
          }

          // Read/reaction pause before the first typed bubble.
          if (!typingRef.current && typingStartedAtRef.current === 0) {
            if (reactionEndsAtRef.current === 0) {
              reactionEndsAtRef.current = Date.now() + reactionDelayMs(0);
            }
            const wait = reactionEndsAtRef.current - Date.now();
            if (wait > 0) {
              setTypingSafe(false);
              await sleep(wait);
              if (queueRef.current[0] !== item) continue;
            }
            reactionEndsAtRef.current = 0;
            typingStartedAtRef.current = Date.now();
            setTypingSafe(true);
          }

          const dur = typingDurationMs(item.content);
          const startedAt = typingStartedAtRef.current || Date.now();
          inFlightRef.current = { item, startMs: startedAt, durMs: dur };
          const remaining = startedAt + dur - Date.now();
          if (remaining > 0) await sleep(remaining);
          inFlightRef.current = null;

          if (queueRef.current[0] === item) {
            queueRef.current.shift();
            setMessages((ms) => [...ms, { role: "assistant", content: item.content, ts: Date.now() }]);
            // Pause between bubbles: indicator briefly turns off, then appears again for the next sentence.
            if (queueRef.current.length > 0 || !doneRef.current) {
              typingStartedAtRef.current = 0;
              reactionEndsAtRef.current = Date.now() + interBubbleGapMs();
              setTypingSafe(false);
            }
          }
        }
      } finally {
        inFlightRef.current = null;
        runningTurnRef.current = false;
      }
    })();
  }, [setTypingSafe]);

  const enqueue = useCallback(
    (item: QueuedItem) => {
      queueRef.current.push(item);
      pump();
    },
    [pump]
  );

  useEffect(() => {
    if (IS_SETTINGS_WINDOW) return;
    let cancelled = false;
    let ready = false;
    const pending: Array<() => void> = [];
    const run = (fn: () => void) => {
      if (ready) fn();
      else pending.push(fn);
    };
    const unsubs: Array<() => void> = [];

    (async () => {
      const regs = await Promise.all([
        listenTurnStart((id) => {
          if (!cancelled) curTurnIdRef.current = Math.max(curTurnIdRef.current, id);
        }),
        listenBubble((e) =>
          run(() => {
            if (e.turn_id < minLiveTurnIdRef.current) return;
            curTurnIdRef.current = Math.max(curTurnIdRef.current, e.turn_id);
            enqueue({ role: "assistant", content: e.text });
          })
        ),
        listenAction((e) => run(() => enqueue({ role: "tool", content: e.text }))),
        listenError((e) =>
          run(() => {
            queueRef.current.push({ role: "error", content: e.message });
            pump();
          })
        ),
        listenDone((turnId) =>
          run(() => {
            if (turnId < minLiveTurnIdRef.current) return;
            doneRef.current = true;
            pump();
          })
        ),
      ]);
      if (cancelled) {
        regs.forEach((f) => f());
        return;
      }
      unsubs.push(...regs);

      try {
        const initial: MessageRow[] = await listMessages(500);
        if (cancelled) return;
        setMessages(
          initial
            .filter((r) => r.role !== "error")
            .map((r) => ({
              role: (r.role === "tool" ? "tool" : r.role === "user" ? "user" : "assistant") as DisplayRole,
              content: r.content,
              ts: r.ts,
            }))
        );
      } catch {
        /* ignore */
      }
      if (cancelled) return;
      ready = true;
      pending.splice(0).forEach((fn) => fn());
    })();

    return () => {
      cancelled = true;
      unsubs.forEach((f) => f());
    };
  }, [enqueue, pump]);

  useEffect(() => {
    if (IS_SETTINGS_WINDOW) return;
    const onFocus = () => {
      notifyWindowFocused().catch(() => {});
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  const lastTypeSentRef = useRef(0);
  const handleTyping = useCallback((active: boolean) => {
    if (!active) {
      lastTypeSentRef.current = 0;
      notifyTyping(false).catch(() => {});
      return;
    }
    const now = Date.now();
    if (now - lastTypeSentRef.current > 800) {
      lastTypeSentRef.current = now;
      notifyTyping(true).catch(() => {});
    }
  }, []);

  const handleClearLocal = useCallback(() => {
    queueRef.current = [];
    doneRef.current = true;
    minLiveTurnIdRef.current = curTurnIdRef.current + 1;
    reactionEndsAtRef.current = 0;
    typingStartedAtRef.current = 0;
    setMessages([]);
    setTypingSafe(false);
    busyRef.current = false;
    pump();
  }, [pump, setTypingSafe]);

  const handleSend = useCallback(
    async (text: string) => {
      const t = text.trim();
      if (!t) return;

      const wasBusy = busyRef.current;
      // Any turn already started has turn_id <= curTurnId; its future bubbles/done are ignored.
      minLiveTurnIdRef.current = curTurnIdRef.current + 1;

      if (wasBusy) {
        const now = Date.now();
        const inf = inFlightRef.current;
        const remaining = inf ? inf.startMs + inf.durMs - now : 0;
        queueRef.current = queueRef.current.filter(
          (q) => inf && q === inf.item && remaining < 800
        );
      } else {
        queueRef.current = [];
      }
      doneRef.current = false;
      busyRef.current = true;
      const chatChars = Array.from(t).length;
      if (typingRef.current) {
        // User interrupted while the AI was already typing: keep the indicator visible smoothly.
        reactionEndsAtRef.current = 0;
        typingStartedAtRef.current = Date.now();
        setTypingSafe(true);
      } else {
        // Read/reaction pause: indicator stays off briefly after receiving the message.
        typingStartedAtRef.current = 0;
        reactionEndsAtRef.current = Date.now() + reactionDelayMs(chatChars);
        setTypingSafe(false);
      }
      setMessages((ms) => [...ms, { role: "user", content: t, ts: Date.now() }]);
      pump();

      try {
        await sendMessage(t);
      } catch (e) {
        queueRef.current = [];
        doneRef.current = true;
        setTypingSafe(false);
        setMessages((ms) => [...ms, { role: "error", content: String(e), ts: Date.now() }]);
        busyRef.current = false;
      }
    },
    [pump, setTypingSafe]
  );

  if (IS_SETTINGS_WINDOW) {
    return <SettingsWindowRoot />;
  }

  return (
    <div className={`h-full ${themeLocal === "dark" ? "wx-dark" : "wx-light"}`}>
      <ChatView
        messages={messages}
        typing={typing}
        theme={themeLocal}
        onToggleTheme={toggleTheme}
        onSend={(t) => void handleSend(t)}
        onTyping={handleTyping}
        onOpenSettings={() => void openSettingsWindow()}
        onClearLocal={handleClearLocal}
      />
    </div>
  );
}
