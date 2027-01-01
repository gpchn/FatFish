import { useCallback, useEffect, useRef, useState } from "react";
import ChatView from "./components/ChatView";
import type { DisplayMsg, DisplayRole, ThemeMode } from "./components/ChatView";
import SettingsView from "./components/SettingsView";
import {
  listenBubble,
  listenAction,
  listenError,
  listenDone,
  sendMessage,
  listMessages,
  notifyWindowFocused,
} from "./lib/tauri";
import type { MessageRow } from "./types";

interface QueuedItem {
  role: DisplayRole;
  content: string;
}

/** Natural pause before sending `nextText`, scaled by character count. */
function naturalPauseMs(nextText: string): number {
  const chars = Array.from(nextText).length;
  // ~0.12s per character + small think buffer; clamp to [0.6s, 3.5s].
  return Math.min(3500, Math.max(600, 450 + chars * 120));
}

function sleep(ms: number): Promise<void> {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

export default function App() {
  const [view, setView] = useState<"chat" | "settings">("chat");
  const [messages, setMessages] = useState<DisplayMsg[]>([]);
  const [busy, setBusy] = useState(false);
  const [typing, setTyping] = useState(false); // true only between bubbles
  const [theme, setTheme] = useState<ThemeMode>(() =>
    localStorage.getItem("wx-theme") === "light" ? "light" : "dark"
  );

  useEffect(() => {
    localStorage.setItem("wx-theme", theme);
  }, [theme]);

  const toggleTheme = useCallback(() => {
    setTheme((t) => (t === "dark" ? "light" : "dark"));
  }, []);

  // Playback queue so we control display rhythm on the client.
  const queueRef = useRef<QueuedItem[]>([]);
  const doneRef = useRef(false);
  const playingRef = useRef(false);
  const emittedInTurnRef = useRef(0);
  const busyRef = useRef(false);

  const finishTurnIfDrained = useCallback(() => {
    if (queueRef.current.length === 0 && doneRef.current) {
      setTyping(false);
      busyRef.current = false;
      setBusy(false);
      emittedInTurnRef.current = 0;
    }
  }, []);

  const pump = useCallback(() => {
    if (playingRef.current) return;
    playingRef.current = true;
    (async () => {
      try {
        while (true) {
          const item = queueRef.current.shift();
          if (!item) {
            if (doneRef.current) {
              setTyping(false);
              finishTurnIfDrained();
            }
            // Queue temporarily empty -> AI is thinking; show NO typing indicator.
            break;
          }

          if (item.role !== "assistant") {
            setTyping(false);
            setMessages((ms) => [...ms, { role: item.role, content: item.content, ts: Date.now() }]);
            continue;
          }

          // Inter-bubble pause proportional to next bubble length (never before 1st bubble).
          if (emittedInTurnRef.current > 0) {
            const pause = naturalPauseMs(item.content);
            setTyping(true);
            await sleep(pause);
            setTyping(false);
          }

          setMessages((ms) => [...ms, { role: "assistant", content: item.content, ts: Date.now() }]);
          emittedInTurnRef.current += 1;
        }
      } finally {
        playingRef.current = false;
        finishTurnIfDrained();
      }
    })();
  }, [finishTurnIfDrained]);

  const enqueue = useCallback(
    (item: QueuedItem) => {
      // A brand-new turn (e.g. proactive message when idle) resets counters.
      if (!busyRef.current && queueRef.current.length === 0 && doneRef.current) {
        emittedInTurnRef.current = 0;
        doneRef.current = false;
        busyRef.current = true;
        setBusy(true);
      }
      queueRef.current.push(item);
      pump();
    },
    [pump]
  );

  useEffect(() => {
    let cancelled = false;
    const unsubs: Array<() => void> = [];

    (async () => {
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

      // Intentionally ignore backend chat:typing events; rhythm is client-side.
      const regs = await Promise.all([
        listenBubble((e) => {
          if (cancelled) return;
          enqueue({ role: "assistant", content: e.text });
        }),
        listenAction((e) => {
          if (cancelled) return;
          enqueue({ role: "tool", content: e.text });
        }),
        listenError((e) => {
          if (cancelled) return;
          queueRef.current.push({ role: "error", content: e.message });
          pump();
        }),
        listenDone(() => {
          if (cancelled) return;
          doneRef.current = true;
          pump();
          finishTurnIfDrained();
        }),
      ]);
      if (cancelled) {
        regs.forEach((f) => f());
      } else {
        unsubs.push(...regs);
      }
    })();

    return () => {
      cancelled = true;
      unsubs.forEach((f) => f());
    };
  }, [enqueue, pump, finishTurnIfDrained]);

  useEffect(() => {
    const onFocus = () => {
      notifyWindowFocused().catch(() => {});
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, []);

  const handleSend = useCallback(async (text: string) => {
    const t = text.trim();
    if (!t || busyRef.current) return;
    queueRef.current = [];
    doneRef.current = false;
    emittedInTurnRef.current = 0;
    busyRef.current = true;
    setBusy(true);
    setTyping(false);
    setMessages((ms) => [...ms, { role: "user", content: t, ts: Date.now() }]);
    try {
      await sendMessage(t);
    } catch (e) {
      queueRef.current.push({ role: "error", content: String(e) });
      doneRef.current = true;
      busyRef.current = false;
      setBusy(false);
      pump();
    }
  }, [pump]);

  return (
    <div className={`h-full ${theme === "dark" ? "wx-dark" : "wx-light"}`}>
      <div className={view === "chat" ? "h-full" : "hidden"}>
        <ChatView
          messages={messages}
          busy={busy}
          typing={typing}
          theme={theme}
          onToggleTheme={toggleTheme}
          onSend={(t) => void handleSend(t)}
          onOpenSettings={() => setView("settings")}
        />
      </div>
      {view === "settings" && (
        <SettingsView onBack={() => setView("chat")} />
      )}
    </div>
  );
}
