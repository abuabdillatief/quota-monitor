import { Info, X } from "lucide-react";

interface LimitationBannerProps {
  onDismiss?: () => void;
  compact?: boolean;
}

export function LimitationBanner({ onDismiss, compact = false }: LimitationBannerProps) {
  return (
    <div className="flex items-start gap-2.5 rounded-xl border border-sky-500/25 bg-sky-500/8 px-3.5 py-2.5 text-xs text-sky-900 dark:border-sky-400/20 dark:bg-sky-500/10 dark:text-sky-200">
      <Info className="mt-0.5 h-4 w-4 shrink-0 text-sky-600 dark:text-sky-400" />
      <div className="min-w-0 flex-1 leading-relaxed">
        <span className="font-semibold">How multi-account monitoring works on macOS:</span>{" "}
        {compact ? (
          <>
            <code className="font-mono">agy</code> stores one active Google OAuth
            session in macOS Keychain with no profile flags. Quota Monitor
            live-polls the currently signed-in account and keeps verified last
            snapshots + live local reset countdowns for inactive accounts without
            ever touching credentials or switching accounts.
          </>
        ) : (
          <>
            Antigravity CLI (<code className="font-mono">agy 1.5.x</code>) uses a
            single active login in macOS Keychain and does not provide profile
            flags. To protect your accounts, Quota Monitor never reads Keychain
            or <code className="font-mono">~/.gemini</code> and never automates
            account switching. Instead, it verifies the currently signed-in
            account via <code className="font-mono">agy login --status</code>{" "}
            before and after every <code className="font-mono">agy usage --json</code>{" "}
            poll, automatically updates that account when you switch, and retains
            last verified snapshots with live local reset countdowns for inactive
            accounts.
          </>
        )}
      </div>
      {onDismiss && (
        <button
          type="button"
          onClick={onDismiss}
          aria-label="Dismiss notice"
          className="rounded p-1 text-sky-700/70 hover:bg-sky-500/15 hover:text-sky-900 dark:text-sky-300/70 dark:hover:text-sky-100"
        >
          <X className="h-3.5 w-3.5" />
        </button>
      )}
    </div>
  );
}
