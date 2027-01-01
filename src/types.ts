export interface MessageRow {
  id: number;
  /** "user" | "assistant" | "tool" */
  role: string;
  /** "user" | "proactive" | "focused" | "system" */
  origin: string;
  content: string;
  /** unix milliseconds */
  ts: number;
}

export interface ConfigView {
  chat_base_url: string;
  chat_api_key: string;
  chat_model: string;
  reflect_base_url: string;
  reflect_api_key: string;
  reflect_model: string;
  embed_base_url: string;
  embed_api_key: string;
  embed_model: string;
  chat_temperature: string;
  night_start: string;
  night_end: string;
  min_interval: string;
  toast_enabled: string;
  autonomy_enabled: string;
  daily_token_budget: string;
  interests: string;
  msg_toast_enabled: string;
  quiet_seconds: string;
  max_collect_seconds: string;
}

export interface ConfigInput {
  chat_base_url: string;
  chat_api_key: string;
  chat_model: string;
  reflect_base_url?: string;
  reflect_api_key?: string;
  reflect_model?: string;
  embed_base_url: string;
  embed_api_key: string;
  embed_model: string;
  chat_temperature?: string;
  night_start?: string;
  night_end?: string;
  min_interval?: string;
  toast_enabled?: string;
  autonomy_enabled?: string;
  daily_token_budget?: string;
  interests?: string;
  msg_toast_enabled?: string;
  quiet_seconds?: string;
  max_collect_seconds?: string;
}

export interface BubbleEvent {
  role: "assistant";
  text: string;
  bubble_index: number;
  origin: string;
}

export interface TypingEvent {
  typing: boolean;
}

export interface ActionEvent {
  text: string;
}

export interface ErrorEvent {
  message: string;
}
