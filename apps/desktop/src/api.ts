import { invoke } from "@tauri-apps/api/core";

/** Mirrors `AppInfo` in src-tauri/src/lib.rs. */
export interface AppInfo {
  name: string;
  version: string;
}

/** Calls the Rust `app_info` command. */
export function appInfo(): Promise<AppInfo> {
  return invoke<AppInfo>("app_info");
}
