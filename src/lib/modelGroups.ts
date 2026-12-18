import type { ModelGroupView } from "../types/quota";

export interface PartitionedModelGroups {
  primary: ModelGroupView | null;
  secondary: ModelGroupView[];
}

/**
 * Splits an account's model groups into a primary group (shown directly on the card)
 * and secondary groups (tucked into a collapsible disclosure).
 *
 * - For Antigravity (`agy`), prioritizes the group matching `/gemini/i` regardless of order.
 * - For other providers (e.g. `codex`), uses the first group as primary.
 */
export function partitionModelGroups(
  providerId: string,
  groups: ModelGroupView[],
): PartitionedModelGroups {
  if (groups.length === 0) {
    return { primary: null, secondary: [] };
  }

  if (providerId.toLowerCase() === "agy") {
    const geminiIdx = groups.findIndex((g) => /gemini/i.test(g.model_group));
    const primaryIdx = geminiIdx >= 0 ? geminiIdx : 0;
    const primary = groups[primaryIdx];
    const secondary = groups.filter((_, i) => i !== primaryIdx);
    return { primary, secondary };
  }

  return {
    primary: groups[0],
    secondary: groups.slice(1),
  };
}

/**
 * Formats a concise summary for a collapsed secondary group button, e.g.:
 * "Claude and GPT (100% 5h · 100% 7d)"
 */
export function formatSecondaryGroupPreview(group: ModelGroupView): string {
  const shortName = group.model_group.replace(/\s+models$/i, "").trim();
  const parts: string[] = [];
  if (group.five_hour_remaining_pct !== null) {
    parts.push(`${Math.round(group.five_hour_remaining_pct)}% 5h`);
  }
  if (group.weekly_remaining_pct !== null) {
    parts.push(`${Math.round(group.weekly_remaining_pct)}% 7d`);
  }
  if (parts.length === 0) {
    return shortName;
  }
  return `${shortName} (${parts.join(" · ")})`;
}
