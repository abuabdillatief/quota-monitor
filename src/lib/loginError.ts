export interface ParsedLoginError {
  message: string;
  verifyUrl: string | null;
}

const VERIFY_MARKER = "\nVERIFY_URL:";

/**
 * Splits an optional untruncated `\nVERIFY_URL:<url>` line from a backend login error message.
 */
export function parseLoginError(raw: string): ParsedLoginError {
  const idx = raw.indexOf(VERIFY_MARKER);
  if (idx === -1) {
    return { message: raw.trim(), verifyUrl: null };
  }
  const message = raw.slice(0, idx).trim();
  const url = raw.slice(idx + VERIFY_MARKER.length).trim();
  return {
    message: message || "Account verification is required to continue.",
    verifyUrl: url.startsWith("https://") ? url : null,
  };
}
