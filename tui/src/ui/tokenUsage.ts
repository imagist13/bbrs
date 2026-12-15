/**
 * Token accounting for the UI.
 *
 * bbrs reports a cumulative session snapshot in `stream_end` (the engine's
 * running total across every LLM call), NOT per-request usage. Each snapshot
 * therefore replaces the previous one. The protocol does not expose current
 * context occupancy, so the UI must not derive one from these numbers.
 */
export interface TokenUsageSnapshot {
  inputTokens: number;
  outputTokens: number;
  cacheReadTokens?: number;
  cacheWriteTokens?: number;
}

export interface SessionTokenUsage {
  /** Cumulative prompt tokens across the session (latest snapshot). */
  inputTokens: number;
  /** Cumulative completion tokens across the session (latest snapshot). */
  outputTokens: number;
  /** Cumulative cache-read tokens (a subset of inputTokens). */
  cacheReadTokens: number;
  /** Cumulative cache-write tokens (a subset of inputTokens). */
  cacheWriteTokens: number;
  /** Cumulative input + output tokens. */
  totalTokens: number;
  /** Number of completed requests observed by the UI. */
  turns: number;
}

export const EMPTY_TOKEN_USAGE: SessionTokenUsage = {
  inputTokens: 0,
  outputTokens: 0,
  cacheReadTokens: 0,
  cacheWriteTokens: 0,
  totalTokens: 0,
  turns: 0,
};

function nonNegative(value: number | undefined): number {
  if (!Number.isFinite(value) || value === undefined || value < 0) {
    return 0;
  }
  return Math.round(value);
}

export function recordTokenUsage(
  current: SessionTokenUsage,
  snapshot: TokenUsageSnapshot,
): SessionTokenUsage {
  const inputTokens = nonNegative(snapshot.inputTokens);
  const outputTokens = nonNegative(snapshot.outputTokens);
  const cacheReadTokens = nonNegative(snapshot.cacheReadTokens);
  const cacheWriteTokens = nonNegative(snapshot.cacheWriteTokens);

  // Interrupted turns end with an all-zero usage report; they did not
  // produce a fresh snapshot and must keep the previous totals.
  if (inputTokens === 0 && outputTokens === 0) {
    return current;
  }

  return {
    inputTokens,
    outputTokens,
    cacheReadTokens,
    cacheWriteTokens,
    totalTokens: inputTokens + outputTokens,
    turns: current.turns + 1,
  };
}

/**
 * Compact token formatting for terminal display: 950, 12.3K, 1.25M.
 */
export function formatTokenCount(tokens: number): string {
  if (!Number.isFinite(tokens) || tokens <= 0) {
    return "0";
  }
  if (tokens < 1_000) {
    return String(Math.round(tokens));
  }
  if (tokens < 100_000) {
    const value = tokens / 1_000;
    return `${value >= 100 ? Math.round(value) : value.toFixed(1).replace(/\.0$/, "")}K`;
  }
  if (tokens < 1_000_000) {
    return `${Math.round(tokens / 1_000)}K`;
  }
  return `${(tokens / 1_000_000).toFixed(2).replace(/\.?0+$/, "")}M`;
}

export function hasTokenUsage(usage: SessionTokenUsage): boolean {
  return usage.turns > 0;
}
