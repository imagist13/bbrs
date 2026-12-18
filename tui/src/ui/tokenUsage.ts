/**
 * Token accounting for the UI.
 *
 * bbrs reports cumulative session snapshots: `usage` after each completed
 * model turn and a final `stream_end` snapshot for the whole run (the
 * engine's running total across every LLM call), NOT per-request usage. Each
 * snapshot therefore replaces the previous one. While a stream is in flight
 * the UI may add an estimated output delta, but exact snapshots replace it.
 * The protocol does not expose current context occupancy, so the UI must not
 * derive one from these numbers.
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

export function applyTokenSnapshot(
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
    turns: current.turns,
  };
}

export function recordTokenUsage(
  current: SessionTokenUsage,
  snapshot: TokenUsageSnapshot,
): SessionTokenUsage {
  const next = applyTokenSnapshot(current, snapshot);
  if (next === current) {
    return current;
  }
  return { ...next, turns: current.turns + 1 };
}

function isCjkLike(codePoint: number): boolean {
  return (
    (codePoint >= 0x2e80 && codePoint <= 0x9fff) ||
    (codePoint >= 0xac00 && codePoint <= 0xd7af) ||
    (codePoint >= 0xf900 && codePoint <= 0xfaff) ||
    (codePoint >= 0xff00 && codePoint <= 0xffef) ||
    (codePoint >= 0x1f300 && codePoint <= 0x1faff) ||
    codePoint >= 0x20000
  );
}

/**
 * Rough live output-token estimate used while a stream is still running.
 * Providers only report exact usage when a model turn finishes, so the UI
 * shows an approximation until the real snapshot arrives. CJK and emoji
 * code points count as one token each; other characters average four per
 * token.
 */
export function estimateTokensFromText(text: string): number {
  if (!text) {
    return 0;
  }
  let wideTokens = 0;
  let narrowChars = 0;
  for (const char of text) {
    const codePoint = char.codePointAt(0) ?? 0;
    if (isCjkLike(codePoint)) {
      wideTokens += 1;
    } else {
      narrowChars += 1;
    }
  }
  return wideTokens + Math.ceil(narrowChars / 4);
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
