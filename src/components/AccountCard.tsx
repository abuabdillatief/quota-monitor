import { useState } from "react";
import {
  AlertTriangle,
  Box,
  Check,
  Copy,
  KeyRound,
  Radio,
  RefreshCw,
  ShieldCheck,
  Terminal,
} from "lucide-react";

import { formatRelativeAge } from "../lib/countdown";
import { getProviderLabel, getStatusMeta } from "../lib/status";
import {
  isContainerProfile,
  type Account,
  type AccountDashboardView,
} from "../types/quota";
import { ModelGroupRow } from "./ModelGroupRow";

interface AccountCardProps {
  view: AccountDashboardView;
  nowMs: number;
  onReloginContainer?: (account: Account) => void;
  onRefresh?: () => void;
}

export function AccountCard({
  view,
  nowMs,
  onReloginContainer,
  onRefresh,
}: AccountCardProps) {
  const {
    account,
    status,
    model_groups,
    has_elapsed_reset_while_inactive,
    needs_relogin,
    relogin_reason,
  } = view;
  const meta = getStatusMeta(status);
  const isContainer = isContainerProfile(account.profile_ref);
  const [copiedCmd, setCopiedCmd] = useState(false);

  const localLoginCmd =
    account.provider_id === "codex" ? "codex login" : "agy login";

  const handleCopyLocalCmd = async () => {
    try {
      await navigator.clipboard.writeText(localLoginCmd);
      setCopiedCmd(true);
      setTimeout(() => setCopiedCmd(false), 2000);
    } catch {
      // ignore
    }
  };

  return (
    <article
      className={`rounded-xl border bg-white p-4 shadow-xs transition-colors dark:bg-zinc-900/70 ${
        needs_relogin
          ? "border-rose-500/50 dark:border-rose-500/40"
          : "border-zinc-200/90 dark:border-zinc-800"
      }`}
    >
      <header className="flex flex-wrap items-start justify-between gap-2 pb-3">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate text-sm font-semibold text-zinc-900 dark:text-zinc-50">
              {account.display_name}
            </h3>
            <span
              className={`rounded px-1.5 py-0.5 text-[10px] font-semibold tracking-wide ${
                account.provider_id === "codex"
                  ? "bg-violet-500/15 text-violet-700 dark:text-violet-300"
                  : "bg-sky-500/15 text-sky-700 dark:text-sky-300"
              }`}
            >
              {getProviderLabel(account.provider_id)}
            </span>
            {isContainer ? (
              <span className="inline-flex items-center gap-1 rounded-full bg-indigo-500/15 px-2 py-0.5 text-[10px] font-medium text-indigo-700 ring-1 ring-indigo-500/30 dark:text-indigo-300">
                <Box className="h-2.5 w-2.5" />
                Container · Live
              </span>
            ) : account.is_currently_active ? (
              <span className="inline-flex items-center gap-1 rounded-full bg-sky-500/15 px-2 py-0.5 text-[10px] font-medium text-sky-700 ring-1 ring-sky-500/30 dark:text-sky-300">
                <Radio className="h-2.5 w-2.5" />
                Local CLI · Live
              </span>
            ) : (
              <span className="inline-flex items-center gap-1 rounded-full bg-zinc-500/10 px-2 py-0.5 text-[10px] font-medium text-zinc-600 ring-1 ring-zinc-500/20 dark:text-zinc-400">
                <Terminal className="h-2.5 w-2.5" />
                Local CLI · last synced{" "}
                {formatRelativeAge(account.last_synced_at_utc, nowMs)}
              </span>
            )}
          </div>
          <div className="mt-1 flex items-center gap-1.5 text-xs text-zinc-500 dark:text-zinc-400">
            <ShieldCheck className="h-3.5 w-3.5 shrink-0 text-emerald-500/80" />
            <span className="truncate font-mono text-[11px]">
              {account.email ?? account.verified_account_id}
            </span>
            {!account.monitoring_enabled && (
              <span className="ml-1 rounded bg-zinc-200 px-1.5 py-0.5 text-[10px] text-zinc-600 dark:bg-zinc-800 dark:text-zinc-400">
                Paused
              </span>
            )}
          </div>
        </div>

        <span
          className={`inline-flex shrink-0 items-center gap-1.5 rounded-full px-2.5 py-1 text-xs font-medium ${meta.badgeClass}`}
        >
          <span className={`h-1.5 w-1.5 rounded-full ${meta.dotClass}`} />
          {meta.label}
        </span>
      </header>

      {needs_relogin && (
        <div className="mb-3 rounded-lg border border-rose-500/35 bg-rose-500/10 p-3 text-xs text-rose-900 dark:text-rose-200">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-start gap-2">
              <KeyRound className="mt-0.5 h-3.5 w-3.5 shrink-0 text-rose-600 dark:text-rose-400" />
              <div>
                <div className="font-semibold">Session expired or signed out</div>
                {relogin_reason && (
                  <div className="mt-0.5 text-[11px] text-rose-800/90 dark:text-rose-300/90">
                    {relogin_reason}
                  </div>
                )}
              </div>
            </div>

            {isContainer && onReloginContainer ? (
              <button
                type="button"
                onClick={() => onReloginContainer(account)}
                className="inline-flex items-center gap-1.5 rounded-lg bg-rose-600 px-3 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-rose-500"
              >
                <KeyRound className="h-3.5 w-3.5" />
                Re-login
              </button>
            ) : (
              <div className="flex flex-wrap items-center gap-1.5">
                <button
                  type="button"
                  onClick={handleCopyLocalCmd}
                  className="inline-flex items-center gap-1 rounded-lg border border-rose-500/35 bg-white/80 px-2.5 py-1 font-mono text-[11px] font-medium text-rose-900 hover:bg-white dark:bg-zinc-900/70 dark:text-rose-200"
                >
                  {copiedCmd ? (
                    <>
                      <Check className="h-3 w-3 text-emerald-500" />
                      Copied `{localLoginCmd}`
                    </>
                  ) : (
                    <>
                      <Copy className="h-3 w-3" />
                      {localLoginCmd}
                    </>
                  )}
                </button>
                {onRefresh && (
                  <button
                    type="button"
                    onClick={onRefresh}
                    className="inline-flex items-center gap-1 rounded-lg bg-rose-600 px-2.5 py-1 text-xs font-medium text-white hover:bg-rose-500"
                  >
                    <RefreshCw className="h-3 w-3" />
                    Re-check Now
                  </button>
                )}
              </div>
            )}
          </div>
        </div>
      )}

      {has_elapsed_reset_while_inactive && !needs_relogin && (
        <div className="mb-3 flex items-start gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-800 dark:text-amber-300">
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
          <span>
            A recorded reset window has elapsed while this account was inactive.
            Switch to this account in{" "}
            <code className="font-mono">{account.provider_id}</code> to verify
            fresh quota.
          </span>
        </div>
      )}

      {account.last_error && !needs_relogin && (
        <div className="mb-3 flex items-start gap-2 rounded-lg border border-rose-500/30 bg-rose-500/10 px-3 py-2 text-xs text-rose-800 dark:text-rose-300">
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
          <span className="break-words">{account.last_error}</span>
        </div>
      )}

      {model_groups.length > 0 ? (
        <div className="space-y-2.5">
          {model_groups.map((group) => (
            <ModelGroupRow
              key={group.model_group}
              group={group}
              isAccountActive={account.is_currently_active}
              nowMs={nowMs}
            />
          ))}
        </div>
      ) : (
        <div className="rounded-lg border border-dashed border-zinc-300 px-3 py-5 text-center text-xs text-zinc-500 dark:border-zinc-700 dark:text-zinc-400">
          No verified quota snapshots yet. Sign into this account via{" "}
          <code className="font-mono">{localLoginCmd}</code> and refresh.
        </div>
      )}
    </article>
  );
}
