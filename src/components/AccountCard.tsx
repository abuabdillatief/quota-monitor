import { AlertTriangle, Box, Radio, ShieldCheck, Terminal } from "lucide-react";

import { formatRelativeAge } from "../lib/countdown";
import { getStatusMeta } from "../lib/status";
import { isContainerProfile, type AccountDashboardView } from "../types/quota";
import { ModelGroupRow } from "./ModelGroupRow";

interface AccountCardProps {
  view: AccountDashboardView;
  nowMs: number;
}

export function AccountCard({ view, nowMs }: AccountCardProps) {
  const { account, status, model_groups, has_elapsed_reset_while_inactive } = view;
  const meta = getStatusMeta(status);
  const isContainer = isContainerProfile(account.profile_ref);

  return (
    <article className="rounded-xl border border-zinc-200/90 bg-white p-4 shadow-xs transition-colors dark:border-zinc-800 dark:bg-zinc-900/70">
      <header className="flex flex-wrap items-start justify-between gap-2 pb-3">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate text-sm font-semibold text-zinc-900 dark:text-zinc-50">
              {account.display_name}
            </h3>
            <span className="rounded bg-zinc-100 px-1.5 py-0.5 font-mono text-[10px] font-medium uppercase tracking-wide text-zinc-600 dark:bg-zinc-800 dark:text-zinc-300">
              {account.provider_id}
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
                Local CLI · last synced {formatRelativeAge(account.last_synced_at_utc, nowMs)}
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

      {has_elapsed_reset_while_inactive && (
        <div className="mb-3 flex items-start gap-2 rounded-lg border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-xs text-amber-800 dark:text-amber-300">
          <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
          <span>
            A recorded reset window has elapsed while this account was inactive.
            Switch to this account in <code className="font-mono">agy</code> to
            verify fresh quota.
          </span>
        </div>
      )}

      {account.last_error && (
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
          <code className="font-mono">agy login</code> and refresh.
        </div>
      )}
    </article>
  );
}
