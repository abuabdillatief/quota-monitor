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
        <span className="font-semibold">Multi-account live monitoring:</span>{" "}
        {compact ? (
          <>
            Your local macOS <code className="font-mono">agy</code> monitors the
            currently signed-in account. Click <strong>+ Add Account</strong> to
            sign into additional accounts inside isolated Docker containers (~2 MiB
            idle RAM each) for simultaneous live polling with zero credential sharing.
          </>
        ) : (
          <>
            Local macOS <code className="font-mono">agy</code> stores one active
            Google OAuth session in Apple Keychain. To live-monitor multiple accounts
            simultaneously without touching your host Keychain or{" "}
            <code className="font-mono">~/.gemini</code>, use{" "}
            <strong>+ Add Isolated Account</strong>. Each account runs in its own
            lightweight Docker container (~2 MiB idle RAM) with an isolated volume,
            polled sequentially via bracketed{" "}
            <code className="font-mono">agy login --status</code> +{" "}
            <code className="font-mono">agy usage --json</code>.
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
