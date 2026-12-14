import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

import type {
  Account,
  AccountInput,
  AppSettings,
  DashboardState,
  DockerStatus,
  ProviderCapabilities,
  StartedContainerLogin,
} from "../types/quota";

export function isTauriRuntime(): boolean {
  return (
    typeof window !== "undefined" &&
    ("__TAURI_INTERNALS__" in window || "__TAURI__" in window)
  );
}

const PREVIEW_SETTINGS: AppSettings = {
  polling_interval_secs: 60,
  stale_threshold_secs: 300,
  agy_binary_path: null,
  codex_binary_path: null,
  theme: "system",
  start_at_login: false,
  notifications_enabled: true,
};

const PREVIEW_STATE: DashboardState = {
  summary: {
    total_accounts: 0,
    monitored_accounts: 0,
    available_accounts: 0,
    waiting_for_reset_accounts: 0,
    near_limit_accounts: 0,
    stale_or_unavailable_accounts: 0,
    needs_relogin_count: 0,
    next_upcoming_reset: null,
    last_successful_sync_utc: null,
    active_cli_account_email: null,
    active_cli_version: null,
    last_poll_error: "Running in browser preview mode (Tauri backend not attached).",
    is_polling: false,
  },
  accounts: [],
  providers: [
    {
      provider_id: "agy",
      display_name: "Antigravity CLI (agy)",
      supports_native_profiles: false,
      supports_background_multi_account: false,
      limitation_note:
        "Antigravity CLI (agy 1.5.x) stores one active session in macOS Keychain with no profile flags.",
    },
  ],
  generated_at_utc: new Date().toISOString(),
};

export async function getDashboardState(): Promise<DashboardState> {
  if (!isTauriRuntime()) return PREVIEW_STATE;
  return invoke<DashboardState>("get_dashboard_state");
}

export async function refreshNow(): Promise<DashboardState> {
  if (!isTauriRuntime()) return PREVIEW_STATE;
  return invoke<DashboardState>("refresh_now");
}

export async function upsertAccount(input: AccountInput): Promise<Account> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri backend required to save accounts");
  }
  return invoke<Account>("upsert_account", { input });
}

export async function deleteAccount(accountId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("delete_account", { accountId });
}

export async function getSettings(): Promise<AppSettings> {
  if (!isTauriRuntime()) return PREVIEW_SETTINGS;
  return invoke<AppSettings>("get_settings");
}

export async function updateSettings(settings: AppSettings): Promise<AppSettings> {
  if (!isTauriRuntime()) return settings;
  return invoke<AppSettings>("update_settings", { settings });
}

export async function getProviderCapabilities(): Promise<ProviderCapabilities[]> {
  if (!isTauriRuntime()) return PREVIEW_STATE.providers;
  return invoke<ProviderCapabilities[]>("get_provider_capabilities");
}

export async function listenDashboardUpdates(
  cb: (state: DashboardState) => void,
): Promise<UnlistenFn> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  return listen<DashboardState>("dashboard-updated", (event) => {
    cb(event.payload);
  });
}

export async function checkDockerStatus(): Promise<DockerStatus> {
  if (!isTauriRuntime()) {
    return {
      available: false,
      image_ready: false,
      codex_image_ready: false,
      runtime_info: null,
      error: "Tauri backend required to check Docker status",
    };
  }
  return invoke<DockerStatus>("check_docker_status");
}

export async function startContainerLogin(
  providerId: string = "agy",
): Promise<StartedContainerLogin> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri backend required to start container login");
  }
  return invoke<StartedContainerLogin>("start_container_login", { providerId });
}

export async function startContainerRelogin(
  accountId: string,
): Promise<StartedContainerLogin> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri backend required to re-login container account");
  }
  return invoke<StartedContainerLogin>("start_container_relogin", { accountId });
}

export async function completeContainerLogin(
  sessionId: string,
  authCode: string | null,
  displayName: string | null,
): Promise<DashboardState> {
  if (!isTauriRuntime()) {
    throw new Error("Tauri backend required to complete container login");
  }
  return invoke<DashboardState>("complete_container_login", {
    sessionId,
    authCode,
    displayName,
  });
}

export async function cancelContainerLogin(sessionId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>("cancel_container_login", { sessionId });
}

export async function openExternalUrl(url: string): Promise<void> {
  if (!isTauriRuntime()) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  return invoke<void>("open_external_url", { url });
}

