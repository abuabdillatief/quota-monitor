import { describe, expect, it } from "vitest";

import { parseLoginError } from "../lib/loginError";

describe("parseLoginError", () => {
  it("returns plain error message when no VERIFY_URL marker is present", () => {
    expect(parseLoginError("Sign-in failed (exit 1): invalid_grant")).toEqual({
      message: "Sign-in failed (exit 1): invalid_grant",
      verifyUrl: null,
    });
  });

  it("extracts untruncated VERIFY_URL cleanly from message", () => {
    const longUrl =
      "https://accounts.google.com/v3/signin/continue?plt=" + "A".repeat(420);
    const raw = `Sign-in failed (exit 1): Error: Your current account is not eligible for Antigravity. Verify your account to continue.\nVERIFY_URL:${longUrl}`;

    const parsed = parseLoginError(raw);
    expect(parsed.message).toBe(
      "Sign-in failed (exit 1): Error: Your current account is not eligible for Antigravity. Verify your account to continue.",
    );
    expect(parsed.verifyUrl).toBe(longUrl);
  });

  it("ignores non-https verification URLs", () => {
    const parsed = parseLoginError("Error\nVERIFY_URL:javascript:alert(1)");
    expect(parsed.verifyUrl).toBeNull();
  });
});
