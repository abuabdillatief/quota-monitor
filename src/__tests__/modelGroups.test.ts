import { describe, expect, it } from "vitest";

import { getRingStrokeColor } from "../components/QuotaRing";
import {
  formatSecondaryGroupPreview,
  partitionModelGroups,
} from "../lib/modelGroups";
import type { ModelGroupView } from "../types/quota";

function makeGroup(
  name: string,
  pct5h: number | null = 80,
  pct7d: number | null = 90,
): ModelGroupView {
  return {
    model_group: name,
    model_group_description: null,
    status: "available",
    five_hour_remaining_pct: pct5h,
    five_hour_reset_at_utc: "2026-12-18T14:00:00Z",
    five_hour_reset_elapsed: false,
    weekly_remaining_pct: pct7d,
    weekly_reset_at_utc: "2026-12-25T10:00:00Z",
    weekly_reset_elapsed: false,
    reset_time_is_estimated: false,
    collected_at_utc: "2026-12-18T08:00:00Z",
    data_source: "agy-cli",
    data_source_version: "1.5.30",
  };
}

describe("partitionModelGroups", () => {
  it("returns null primary and empty secondary when groups is empty", () => {
    expect(partitionModelGroups("agy", [])).toEqual({
      primary: null,
      secondary: [],
    });
  });

  it("prioritizes Gemini Models for agy regardless of array order", () => {
    const claude = makeGroup("Claude and GPT models", 100, 100);
    const gemini = makeGroup("Gemini Models", 75, 93);
    const other = makeGroup("Experimental Models", 50, 60);

    const res = partitionModelGroups("agy", [claude, gemini, other]);
    expect(res.primary?.model_group).toBe("Gemini Models");
    expect(res.secondary.map((g) => g.model_group)).toEqual([
      "Claude and GPT models",
      "Experimental Models",
    ]);
  });

  it("falls back to first group for agy when no Gemini group exists", () => {
    const first = makeGroup("Claude and GPT models", 100, 100);
    const second = makeGroup("Other pool", 50, 50);

    const res = partitionModelGroups("agy", [first, second]);
    expect(res.primary?.model_group).toBe("Claude and GPT models");
    expect(res.secondary.map((g) => g.model_group)).toEqual(["Other pool"]);
  });

  it("handles single-group and multi-group Codex accounts cleanly", () => {
    const codexFree = makeGroup("Codex", null, 88);
    expect(partitionModelGroups("codex", [codexFree])).toEqual({
      primary: codexFree,
      secondary: [],
    });

    const codexPlus = makeGroup("Codex Plus", 70, 90);
    const codexSpark = makeGroup("Codex Spark", 100, 100);
    const res = partitionModelGroups("codex", [codexPlus, codexSpark]);
    expect(res.primary?.model_group).toBe("Codex Plus");
    expect(res.secondary.map((g) => g.model_group)).toEqual(["Codex Spark"]);
  });
});

describe("formatSecondaryGroupPreview", () => {
  it("formats concise preview stripping trailing 'models'", () => {
    expect(
      formatSecondaryGroupPreview(makeGroup("Claude and GPT models", 100, 99.6)),
    ).toBe("Claude and GPT (100% 5h · 100% 7d)");

    expect(
      formatSecondaryGroupPreview(makeGroup("Codex Free", null, 82.4)),
    ).toBe("Codex Free (82% 7d)");
  });
});

describe("getRingStrokeColor", () => {
  it("maps thresholds to emerald, sky, amber, rose, and stale zinc", () => {
    expect(getRingStrokeColor(75, false)).toContain("emerald");
    expect(getRingStrokeColor(50, false)).toContain("emerald");
    expect(getRingStrokeColor(35, false)).toContain("sky");
    expect(getRingStrokeColor(12, false)).toContain("amber");
    expect(getRingStrokeColor(4, false)).toContain("rose");
    expect(getRingStrokeColor(0, false)).toContain("rose");
    expect(getRingStrokeColor(90, true)).toContain("zinc");
    expect(getRingStrokeColor(null, false)).toContain("zinc");
  });
});
