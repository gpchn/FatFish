import type { MouseEvent as ReactMouseEvent } from "react";
import { listen } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { ConfigInput, ConfigView, MessageRow } from "../types";

// shortcut: tao 0.38 的 dragging 标志在“按下已松开后才收到 startDragging”时会永久卡死，
// 所以等鼠标真正拖动后再调用；tao 修复（PR #1472）后可改回 data-tauri-drag-region。
export function handleWindowDragMouseDown(e: ReactMouseEvent<HTMLElement>) {
  if (e.button !== 0) return;
  if ((e.target as HTMLElement).closest("button,a,input,select,textarea,label,[role='button']")) return;
  e.preventDefault();
  const win = getCurrentWindow();
  if (e.detail === 2) {
    void win.toggleMaximize().catch(() => {});
    return;
  }
  const startX = e.clientX;
  const startY = e.clientY;
  const onMove = (ev: MouseEvent) => {
    if (!(ev.buttons & 1)) return cleanup();
    if (Math.hypot(ev.clientX - startX, ev.clientY - startY) < 4) return;
    cleanup();
    void win.startDragging().catch(() => {});
  };
  const cleanup = () => {
    window.removeEventListener("mousemove", onMove);
    window.removeEventListener("mouseup", cleanup);
  };
  window.addEventListener("mousemove", onMove);
  window.addEventListener("mouseup", cleanup);
}

export type UnlistenFn = () => void;

export interface BubbleEvent {
  text: string;
  bubble_index: number;
  origin: string;
  has_more: boolean;
  turn_id: number;
}

export interface ActionEvent {
  text: string;
}

export interface ErrorEvent {
  message: string;
}

export const listenBubble = (cb: (e: BubbleEvent) => void): Promise<UnlistenFn> =>
  listen<BubbleEvent>("chat:bubble", (ev) => cb(ev.payload));

export const listenAction = (cb: (e: ActionEvent) => void): Promise<UnlistenFn> =>
  listen<ActionEvent>("chat:action", (ev) => cb(ev.payload));

export const listenError = (cb: (e: ErrorEvent) => void): Promise<UnlistenFn> =>
  listen<ErrorEvent>("chat:error", (ev) => cb(ev.payload));

export const listenDone = (cb: (turnId: number) => void): Promise<UnlistenFn> =>
  listen<{ turn_id: number }>("chat:done", (ev) => cb(ev.payload.turn_id));

export const listenTurnStart = (cb: (turnId: number) => void): Promise<UnlistenFn> =>
  listen<{ turn_id: number }>("chat:turn_start", (ev) => cb(ev.payload.turn_id));

export const sendMessage = (text: string): Promise<void> =>
  invoke("send_message", { text });

export const listMessages = (limit = 500): Promise<MessageRow[]> =>
  invoke("list_messages", { limit });

export const getConfig = (): Promise<ConfigView> => invoke("get_config");

export const saveConfig = (cfg: ConfigInput): Promise<void> =>
  invoke("save_config", { cfg });

export const listenConfigChanged = (cb: () => void): Promise<UnlistenFn> =>
  listen("config:changed", () => cb());

export const testConnection = (
  kind: "chat" | "embed",
  cfg: ConfigInput
): Promise<string> => invoke("test_connection", { kind, cfg });

export const notifyWindowFocused = (): Promise<void> =>
  invoke("on_window_focused");

export const openSettingsWindow = (): Promise<void> =>
  invoke("open_settings");

export const clearChatHistory = (): Promise<void> =>
  invoke("clear_chat_history");

export const readSticker = (name: string): Promise<number[]> =>
  invoke("read_sticker", { name });

export interface UserAvatarData {
  bytes: number[];
  ext: string;
}

export const getUserAvatar = (): Promise<UserAvatarData | null> =>
  invoke("get_user_avatar");

export const saveUserAvatar = (bytes: number[], ext: string): Promise<void> =>
  invoke("save_user_avatar", { bytes, ext });

export const clearUserAvatar = (): Promise<void> => invoke("clear_user_avatar");

export interface LogEntry {
  id: number;
  ts: number;
  level: string;
  category: string;
  summary: string;
  detail: string;
}

export const getLogs = (limit = 400): Promise<LogEntry[]> =>
  invoke("get_logs", { limit });

export const notifyTyping = (typing: boolean): Promise<void> =>
  invoke("notify_user_typing", { typing });

export const clearLogs = (): Promise<void> => invoke("clear_logs");

export const exportLogs = (): Promise<string> => invoke("export_logs");
