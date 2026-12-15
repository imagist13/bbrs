/**
 * Parses the informational messages emitted by bbrs around compaction.
 *
 * The current stdio protocol has no dedicated compaction events, but the
 * engine emits `Info` (and `Error`) messages with a stable prefix once a
 * compaction pass completes, is skipped, or fails. Parsing them here keeps
 * the UI logic out of the event switch and makes the categories testable.
 */
export type CompactionCategory =
  | "autocompact"
  | "microcompact"
  | "skipped"
  | "disabled"
  | "error";

export interface CompactionNotice {
  kind: "compaction";
  id: string;
  category: CompactionCategory;
  /** Short human-readable summary shown on the card header line. */
  summary: string;
  /** Original message from the engine, shown in expanded/details views. */
  raw: string;
  timestamp: string;
}

function numberFrom(value: string | undefined): number | undefined {
  if (!value) {
    return undefined;
  }
  const parsed = Number(value.replaceAll("_", ""));
  return Number.isFinite(parsed) ? parsed : undefined;
}

export function parseCompactionNotice(
  message: string,
  id: string,
  timestamp: string = new Date().toISOString(),
): CompactionNotice | undefined {
  const text = message.trim();

  const summarized = text.match(
    /^Autocompact:\s+summarized\s+(\d+)\s+messages\s+\((\d[\d_]*)\s+tokens\s+→\s+compact\)/,
  );
  if (summarized) {
    const messages = numberFrom(summarized[1]);
    const tokens = numberFrom(summarized[2]);
    const plural = messages === 1 ? "message" : "messages";
    return {
      kind: "compaction",
      id,
      category: "autocompact",
      summary:
        messages !== undefined && tokens !== undefined
          ? `Summarized ${messages} ${plural} · context was ${tokensToShort(tokens)} tokens`
          : "Summarized conversation",
      raw: text,
      timestamp,
    };
  }

  const micro = text.match(
    /^Microcompact:\s+cleared\s+(\d+)\s+tool results\s+\(~(\d[\d_]*)\s+tokens freed\)/,
  );
  if (micro) {
    const cleared = numberFrom(micro[1]);
    const freed = numberFrom(micro[2]);
    const plural = cleared === 1 ? "tool result" : "tool results";
    return {
      kind: "compaction",
      id,
      category: "microcompact",
      summary:
        cleared !== undefined && freed !== undefined
          ? `Cleared ${cleared} ${plural} · ~${tokensToShort(freed)} tokens freed`
          : "Cleared old tool results",
      raw: text,
      timestamp,
    };
  }

  if (text.startsWith("Autocompact: skipped")) {
    return {
      kind: "compaction",
      id,
      category: "skipped",
      summary: "Skipped · summarizer circuit breaker is open",
      raw: text,
      timestamp,
    };
  }

  if (text.startsWith("Autocompact: disabled")) {
    return {
      kind: "compaction",
      id,
      category: "disabled",
      summary: "Disabled in configuration",
      raw: text,
      timestamp,
    };
  }

  if (text.startsWith("Autocompact failed:")) {
    const reason = text.slice("Autocompact failed:".length).trim();
    return {
      kind: "compaction",
      id,
      category: "error",
      summary: reason ? `Failed · ${reason}` : "Failed",
      raw: text,
      timestamp,
    };
  }

  return undefined;
}

function tokensToShort(tokens: number): string {
  if (tokens < 1_000) {
    return String(tokens);
  }
  if (tokens < 1_000_000) {
    return `${(tokens / 1_000).toFixed(1).replace(/\.0$/, "")}K`;
  }
  return `${(tokens / 1_000_000).toFixed(1).replace(/\.0$/, "")}M`;
}
