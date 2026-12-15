import { useEffect, useState } from "react";
import {
  AlertCircle,
  Box,
  Check,
  Copy,
  ExternalLink,
  KeyRound,
  Loader2,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  X,
} from "lucide-react";

import { parseLoginError } from "../lib/loginError";
import {
  cancelContainerLogin,
  checkDockerStatus,
  completeContainerLogin,
  openExternalUrl,
  startContainerLogin,
  startContainerRelogin,
} from "../lib/tauri";
import type {
  Account,
  DashboardState,
  DockerStatus,
  StartedContainerLogin,
} from "../types/quota";

interface AddContainerAccountModalProps {
  open: boolean;
  reloginAccount?: Account | null;
  onClose: () => void;
  onCompleted: (state: DashboardState) => void;
}

export function AddContainerAccountModal({
  open,
  reloginAccount = null,
  onClose,
  onCompleted,
}: AddContainerAccountModalProps) {
  const isRelogin = Boolean(reloginAccount);
  const [providerId, setProviderId] = useState<"agy" | "codex">("agy");
  const [dockerStatus, setDockerStatus] = useState<DockerStatus | null>(null);
  const [checkingDocker, setCheckingDocker] = useState(false);
  const [displayName, setDisplayName] = useState("");
  const [session, setSession] = useState<StartedContainerLogin | null>(null);
  const [authCode, setAuthCode] = useState("");
  const [busy, setBusy] = useState(false);
  const [statusMessage, setStatusMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [copiedVerify, setCopiedVerify] = useState(false);

  useEffect(() => {
    if (!open) return;
    setError(null);
    setStatusMessage(null);
    setSession(null);
    setAuthCode("");
    setDisplayName(reloginAccount?.display_name ?? "");
    setProviderId(reloginAccount?.provider_id === "codex" ? "codex" : "agy");
    setCheckingDocker(true);
    checkDockerStatus()
      .then((st) => setDockerStatus(st))
      .catch((err) =>
        setDockerStatus({
          available: false,
          image_ready: false,
          codex_image_ready: false,
          runtime_info: null,
          error: err instanceof Error ? err.message : String(err),
        }),
      )
      .finally(() => setCheckingDocker(false));
  }, [open, reloginAccount]);

  if (!open) return null;

  const selectedImageReady =
    providerId === "codex"
      ? Boolean(dockerStatus?.codex_image_ready)
      : Boolean(dockerStatus?.image_ready);

  const parsedError = error ? parseLoginError(error) : null;

  const handleOpenVerifyUrl = async (url: string) => {
    try {
      await openExternalUrl(url);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCopyVerifyUrl = async (url: string) => {
    try {
      await navigator.clipboard.writeText(url);
      setCopiedVerify(true);
      setTimeout(() => setCopiedVerify(false), 2500);
    } catch {
      // ignore clipboard errors
    }
  };

  const handleClose = async () => {
    if (session) {
      try {
        await cancelContainerLogin(session.session_id);
      } catch {
        // Best-effort cleanup
      }
    }
    setSession(null);
    setAuthCode("");
    setError(null);
    onClose();
  };

  const handleStartSignIn = async () => {
    setError(null);
    setBusy(true);
    if (isRelogin && reloginAccount) {
      setStatusMessage(
        `Starting in-place re-login inside existing ${reloginAccount.display_name} container…`,
      );
    } else {
      setStatusMessage(
        selectedImageReady
          ? `Starting isolated ${providerId === "codex" ? "Codex" : "Antigravity"} container and requesting sign-in…`
          : `Building isolated ${providerId === "codex" ? "Codex" : "Antigravity"} image (~1 min, one-time) and starting sign-in…`,
      );
    }
    try {
      const started =
        isRelogin && reloginAccount
          ? await startContainerRelogin(reloginAccount.id)
          : await startContainerLogin(providerId);
      setSession(started);
      setStatusMessage(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setStatusMessage(null);
    } finally {
      setBusy(false);
    }
  };

  const handleOpenBrowser = async () => {
    if (!session) return;
    setError(null);
    try {
      await openExternalUrl(session.auth_url);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCopyAndOpenCodex = async () => {
    if (!session) return;
    setError(null);
    if (session.device_code) {
      try {
        await navigator.clipboard.writeText(session.device_code);
        setCopied(true);
        setTimeout(() => setCopied(false), 2500);
      } catch {
        // continue opening browser even if clipboard unavailable
      }
    }
    try {
      await openExternalUrl(session.auth_url);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  };

  const handleCopyUrl = async () => {
    if (!session) return;
    try {
      await navigator.clipboard.writeText(session.auth_url);
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setError("Could not copy URL to clipboard");
    }
  };

  const handleCompleteSignIn = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!session) return;
    setError(null);
    setBusy(true);
    setStatusMessage(
      session.provider_id === "codex"
        ? "Waiting for OpenAI device approval & fetching initial quota…"
        : "Verifying account and fetching initial quota…",
    );
    try {
      const updated = await completeContainerLogin(
        session.session_id,
        session.provider_id === "codex" ? null : authCode,
        isRelogin ? null : displayName.trim() || null,
      );
      setSession(null);
      setAuthCode("");
      setStatusMessage(null);
      onCompleted(updated);
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
      setStatusMessage(null);
      setSession(null);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div
      role="dialog"
      aria-modal="true"
      aria-labelledby="add-container-title"
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-xs"
    >
      <div className="w-full max-w-lg rounded-2xl border border-zinc-200 bg-white p-5 shadow-xl dark:border-zinc-800 dark:bg-zinc-900">
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-2.5">
            <div
              className={`flex h-9 w-9 items-center justify-center rounded-xl ring-1 ${
                isRelogin
                  ? "bg-rose-500/15 text-rose-600 ring-rose-500/30 dark:text-rose-400"
                  : "bg-sky-500/15 text-sky-600 ring-sky-500/30 dark:text-sky-400"
              }`}
            >
              {isRelogin ? (
                <KeyRound className="h-4.5 w-4.5" />
              ) : (
                <Box className="h-4.5 w-4.5" />
              )}
            </div>
            <div>
              <h2
                id="add-container-title"
                className="text-sm font-semibold text-zinc-900 dark:text-zinc-50"
              >
                {isRelogin && reloginAccount
                  ? `Re-login — ${reloginAccount.display_name}`
                  : "Add Isolated Account"}
              </h2>
              <p className="text-xs text-zinc-500 dark:text-zinc-400">
                {isRelogin
                  ? "Re-authenticates in place without losing account settings or quota history"
                  : "Runs in its own isolated container (~2 MiB idle RAM) for live monitoring"}
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={handleClose}
            disabled={busy}
            aria-label="Close modal"
            className="rounded-lg p-1 text-zinc-400 hover:bg-zinc-100 hover:text-zinc-700 disabled:opacity-50 dark:hover:bg-zinc-800"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="mt-4 space-y-3.5">
          {checkingDocker ? (
            <div className="flex items-center gap-2 rounded-xl border border-zinc-200 bg-zinc-50 px-3 py-2.5 text-xs text-zinc-600 dark:border-zinc-800 dark:bg-zinc-950/60 dark:text-zinc-300">
              <Loader2 className="h-3.5 w-3.5 animate-spin text-sky-500" />
              Checking local Docker runtime…
            </div>
          ) : dockerStatus && !dockerStatus.available ? (
            <div className="flex items-start gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-2.5 text-xs text-rose-800 dark:text-rose-200">
              <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-rose-500" />
              <div>
                <div className="font-semibold">Docker runtime is not running</div>
                <p className="mt-0.5 text-rose-700/90 dark:text-rose-300/90">
                  Start Colima or Docker Desktop, then reopen this dialog.
                  {dockerStatus.error ? ` (${dockerStatus.error})` : ""}
                </p>
              </div>
            </div>
          ) : (
            dockerStatus && (
              <div className="flex items-center justify-between rounded-xl border border-emerald-500/25 bg-emerald-500/8 px-3 py-2 text-xs text-emerald-800 dark:border-emerald-500/20 dark:bg-emerald-500/10 dark:text-emerald-200">
                <span className="inline-flex items-center gap-1.5">
                  <ShieldCheck className="h-3.5 w-3.5 text-emerald-600 dark:text-emerald-400" />
                  Docker ready
                  {dockerStatus.runtime_info ? ` · ${dockerStatus.runtime_info}` : ""}
                </span>
                <span className="font-mono text-[11px]">
                  {isRelogin
                    ? "Existing container"
                    : selectedImageReady
                      ? "Base image ready"
                      : "Will build image (~1 min, one-time)"}
                </span>
              </div>
            )
          )}

          {parsedError &&
            (parsedError.verifyUrl ? (
              <div className="space-y-2.5 rounded-xl border border-amber-500/40 bg-amber-500/10 p-3.5 text-xs text-amber-950 dark:border-amber-400/30 dark:bg-amber-500/12 dark:text-amber-100">
                <div className="flex items-start gap-2">
                  <ShieldAlert className="mt-0.5 h-4 w-4 shrink-0 text-amber-600 dark:text-amber-400" />
                  <div className="min-w-0 flex-1">
                    <div className="font-semibold">
                      Account Verification Required
                    </div>
                    <p className="mt-0.5 break-words text-amber-900/90 dark:text-amber-200/90">
                      {parsedError.message}
                    </p>
                  </div>
                </div>
                <div className="flex flex-wrap items-center gap-2 pt-0.5">
                  <button
                    type="button"
                    onClick={() => handleOpenVerifyUrl(parsedError.verifyUrl!)}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-amber-600 px-3 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-amber-500"
                  >
                    <ExternalLink className="h-3.5 w-3.5" />
                    Open Verification Page
                  </button>
                  <button
                    type="button"
                    onClick={() => handleCopyVerifyUrl(parsedError.verifyUrl!)}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-amber-500/40 bg-white/80 px-3 py-1.5 text-xs font-medium text-amber-950 hover:bg-white dark:bg-zinc-900/70 dark:text-amber-100 dark:hover:bg-zinc-900"
                  >
                    {copiedVerify ? (
                      <>
                        <Check className="h-3.5 w-3.5 text-emerald-500" />
                        Copied
                      </>
                    ) : (
                      <>
                        <Copy className="h-3.5 w-3.5" />
                        Copy Verification Link
                      </>
                    )}
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    onClick={handleStartSignIn}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-sky-500 disabled:opacity-50"
                  >
                    <RefreshCw className="h-3.5 w-3.5" />
                    I&apos;ve Verified — Retry Sign-In
                  </button>
                </div>
              </div>
            ) : (
              <div className="flex items-start gap-2 rounded-xl border border-rose-500/30 bg-rose-500/10 px-3 py-2.5 text-xs text-rose-800 dark:text-rose-200">
                <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-rose-500" />
                <span className="break-words">{parsedError.message}</span>
              </div>
            ))}

          {statusMessage && (
            <div className="flex items-center gap-2 rounded-xl border border-sky-500/25 bg-sky-500/10 px-3 py-2.5 text-xs text-sky-800 dark:text-sky-200">
              <Loader2 className="h-3.5 w-3.5 animate-spin shrink-0 text-sky-500" />
              <span>{statusMessage}</span>
            </div>
          )}

          {!session ? (
            <div className="space-y-3">
              {!isRelogin && (
                <div className="space-y-1.5 text-xs">
                  <span className="font-medium text-zinc-700 dark:text-zinc-300">
                    CLI Provider
                  </span>
                  <div className="grid grid-cols-2 gap-2">
                    {(
                      [
                        ["agy", "Antigravity (agy)", "Google OAuth"],
                        ["codex", "Codex (codex)", "OpenAI Device Auth"],
                      ] as const
                    ).map(([id, label, sub]) => (
                      <button
                        key={id}
                        type="button"
                        disabled={busy}
                        onClick={() => setProviderId(id)}
                        className={`rounded-xl border px-3 py-2 text-left transition-colors ${
                          providerId === id
                            ? "border-sky-500 bg-sky-500/10 text-zinc-900 dark:text-zinc-50"
                            : "border-zinc-200 bg-white text-zinc-600 hover:bg-zinc-50 dark:border-zinc-800 dark:bg-zinc-950 dark:text-zinc-400"
                        }`}
                      >
                        <div className="font-semibold">{label}</div>
                        <div className="text-[11px] text-zinc-500 dark:text-zinc-400">
                          {sub}
                        </div>
                      </button>
                    ))}
                  </div>
                </div>
              )}

              {!isRelogin && (
                <label className="block space-y-1 text-xs">
                  <span className="font-medium text-zinc-700 dark:text-zinc-300">
                    Account label (optional)
                  </span>
                  <input
                    type="text"
                    placeholder="e.g. Work Pro, Personal Ultra"
                    value={displayName}
                    onChange={(e) => setDisplayName(e.target.value)}
                    disabled={busy}
                    className="w-full rounded-lg border border-zinc-300 bg-white px-3 py-2 text-xs dark:border-zinc-700 dark:bg-zinc-950"
                  />
                  <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
                    Leave blank to use the verified email prefix automatically.
                  </span>
                </label>
              )}

              <div className="flex justify-end gap-2 pt-1">
                <button
                  type="button"
                  onClick={handleClose}
                  disabled={busy}
                  className="rounded-lg border border-zinc-300 px-3 py-1.5 text-xs font-medium text-zinc-700 hover:bg-zinc-100 disabled:opacity-50 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
                >
                  Cancel
                </button>
                <button
                  type="button"
                  onClick={handleStartSignIn}
                  disabled={busy || checkingDocker || !dockerStatus?.available}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3.5 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-sky-500 disabled:opacity-50"
                >
                  {busy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                  {providerId === "codex"
                    ? "Start OpenAI Sign-In"
                    : "Start Google Sign-In"}
                </button>
              </div>
            </div>
          ) : session.provider_id === "codex" ? (
            <form onSubmit={handleCompleteSignIn} className="space-y-3.5">
              <div className="rounded-xl border border-violet-500/30 bg-violet-500/8 p-4 text-center dark:bg-violet-500/10">
                <div className="text-[11px] font-medium uppercase tracking-wider text-violet-700 dark:text-violet-300">
                  One-time Device Code
                </div>
                <div className="mt-1.5 font-mono text-2xl font-bold tracking-widest text-zinc-900 select-all dark:text-zinc-50">
                  {session.device_code ?? "—"}
                </div>
                <p className="mt-2 text-[11px] text-zinc-600 dark:text-zinc-400">
                  Open OpenAI sign-in, paste this code, approve access, then click{" "}
                  <strong>Check & Complete Sign-In</strong> below.
                </p>
                <div className="mt-3 flex flex-wrap justify-center gap-2">
                  <button
                    type="button"
                    onClick={handleCopyAndOpenCodex}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-violet-600 px-3.5 py-1.5 text-xs font-medium text-white hover:bg-violet-500"
                  >
                    {copied ? (
                      <>
                        <Check className="h-3.5 w-3.5" />
                        Code Copied · Browser Opened
                      </>
                    ) : (
                      <>
                        <ExternalLink className="h-3.5 w-3.5" />
                        Copy Code & Open OpenAI Sign-In
                      </>
                    )}
                  </button>
                  <button
                    type="button"
                    onClick={handleCopyUrl}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-300 bg-white px-3 py-1.5 text-xs font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
                  >
                    <Copy className="h-3.5 w-3.5" />
                    Copy URL
                  </button>
                </div>
              </div>

              <div className="flex justify-end gap-2 pt-1">
                <button
                  type="button"
                  onClick={handleClose}
                  disabled={busy}
                  className="rounded-lg border border-zinc-300 px-3 py-1.5 text-xs font-medium text-zinc-700 hover:bg-zinc-100 disabled:opacity-50 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  disabled={busy}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-emerald-500 disabled:opacity-50"
                >
                  {busy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                  Check & Complete Sign-In
                </button>
              </div>
            </form>
          ) : (
            <form onSubmit={handleCompleteSignIn} className="space-y-3">
              <div className="rounded-xl border border-zinc-200 bg-zinc-50 p-3 text-xs dark:border-zinc-800 dark:bg-zinc-950/60">
                <div className="font-medium text-zinc-800 dark:text-zinc-200">
                  Step 1 — Sign in with the Google account you want to monitor
                </div>
                <p className="mt-1 text-[11px] text-zinc-500 dark:text-zinc-400">
                  Open the link below in your browser, approve access, then copy the
                  authorization code (or full callback URL) and paste it below.
                </p>
                <div className="mt-2.5 flex flex-wrap items-center gap-2">
                  <button
                    type="button"
                    onClick={handleOpenBrowser}
                    className="inline-flex items-center gap-1.5 rounded-lg bg-sky-600 px-3 py-1.5 text-xs font-medium text-white hover:bg-sky-500"
                  >
                    <ExternalLink className="h-3.5 w-3.5" />
                    Open Google Sign-In
                  </button>
                  <button
                    type="button"
                    onClick={handleCopyUrl}
                    className="inline-flex items-center gap-1.5 rounded-lg border border-zinc-300 bg-white px-3 py-1.5 text-xs font-medium text-zinc-700 hover:bg-zinc-100 dark:border-zinc-700 dark:bg-zinc-900 dark:text-zinc-200 dark:hover:bg-zinc-800"
                  >
                    {copied ? (
                      <>
                        <Check className="h-3.5 w-3.5 text-emerald-500" />
                        Copied URL
                      </>
                    ) : (
                      <>
                        <Copy className="h-3.5 w-3.5" />
                        Copy URL
                      </>
                    )}
                  </button>
                </div>
              </div>

              <label className="block space-y-1 text-xs">
                <span className="font-medium text-zinc-700 dark:text-zinc-300">
                  Step 2 — Paste authorization code or callback URL
                </span>
                <input
                  type="text"
                  required
                  autoFocus
                  placeholder="4/0A... or http://localhost:.../callback?code=..."
                  value={authCode}
                  onChange={(e) => setAuthCode(e.target.value)}
                  disabled={busy}
                  className="w-full rounded-lg border border-zinc-300 bg-white px-3 py-2 font-mono text-xs dark:border-zinc-700 dark:bg-zinc-950"
                />
                <span className="text-[11px] text-zinc-500 dark:text-zinc-400">
                  Piped directly to the isolated container in memory — never saved or logged.
                </span>
              </label>

              <div className="flex justify-end gap-2 pt-1">
                <button
                  type="button"
                  onClick={handleClose}
                  disabled={busy}
                  className="rounded-lg border border-zinc-300 px-3 py-1.5 text-xs font-medium text-zinc-700 hover:bg-zinc-100 disabled:opacity-50 dark:border-zinc-700 dark:text-zinc-300 dark:hover:bg-zinc-800"
                >
                  Cancel
                </button>
                <button
                  type="submit"
                  disabled={busy || !authCode.trim()}
                  className="inline-flex items-center gap-1.5 rounded-lg bg-emerald-600 px-3.5 py-1.5 text-xs font-medium text-white shadow-xs hover:bg-emerald-500 disabled:opacity-50"
                >
                  {busy && <Loader2 className="h-3.5 w-3.5 animate-spin" />}
                  Complete Sign-In
                </button>
              </div>
            </form>
          )}
        </div>
      </div>
    </div>
  );
}
