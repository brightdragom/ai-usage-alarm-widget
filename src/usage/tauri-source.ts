import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Source } from "./source";

function subscribe<T>(event: string, listener: (payload: T) => void): () => void {
  const pending = listen<T>(event, ({ payload }) => listener(payload));
  return () => void pending.then((unlisten) => unlisten());
}

export const tauriSource: Source = {
  snapshots: () => invoke("get_snapshots"),
  history: (provider, spanSecs) => invoke("get_history", { provider, spanSecs }),
  refresh: () => invoke("refresh"),
  recentAlerts: () => invoke("get_recent_alerts"),
  log: () => invoke("get_log"),
  settings: () => invoke("get_settings"),
  updateSettings: (settings) => invoke("update_settings", { settings }),
  setApiKey: (provider, key) => invoke("set_api_key", { provider, key }),
  deleteApiKey: (provider) => invoke("delete_api_key", { provider }),
  connectTool: (provider) => invoke("connect_tool", { provider }),
  cancelConnectTool: (provider) => invoke("cancel_connect_tool", { provider }),
  connecting: () => invoke("get_connecting"),
  autostart: () => invoke("get_autostart"),
  setAutostart: (enabled) => invoke("set_autostart", { enabled }),
  connection: () => invoke("get_connection"),
  setConnected: (connected) => invoke("set_connected", { connected }),
  testPhoneAlert: () => invoke("test_phone_alert"),
  connectTelegram: (token, code) => invoke("connect_telegram", { token, code }),
  disconnectTelegram: () => invoke("disconnect_telegram"),
  openTelegram: (name, code) => invoke("open_telegram", { name, code }),
  openSettings: () => invoke("open_settings"),
  version: () => invoke("get_version"),
  fitWidget: (width, height) => invoke("fit_widget", { width, height }),
  onUsageChanged: (listener) => subscribe<null>("usage-changed", () => listener()),
  onSettingsChanged: (listener) => subscribe("settings-changed", listener),
  onPeekChanged: (listener) => subscribe("peek-changed", listener),
};
