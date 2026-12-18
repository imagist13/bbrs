// Reset every common mouse-reporting mode before changing capture. A previous
// terminal session that exited abruptly can leave event-motion or legacy
// coordinate reporting enabled, which produces floods of unrelated reports.
const MOUSE_MODE_RESET =
  "\x1b[?1000l\x1b[?1002l\x1b[?1003l\x1b[?1005l\x1b[?1006l\x1b[?1015l\x1b[?1016l";
export const MOUSE_ENABLE_SEQUENCE = `${MOUSE_MODE_RESET}\x1b[?1000h\x1b[?1006h`;
export const MOUSE_DISABLE_SEQUENCE = MOUSE_MODE_RESET;
export const ENTER_ALT_SCREEN = "\x1b[?1049h\x1b[2J\x1b[H";
export const EXIT_ALT_SCREEN = "\x1b[?1049l";

export type SgrMouseButton =
  | "left"
  | "middle"
  | "right"
  | "wheel-up"
  | "wheel-down"
  | "other";

export interface SgrMouseEvent {
  button: SgrMouseButton;
  release: boolean;
  motion: boolean;
  /** 1-based terminal column. */
  x: number;
  /** 1-based terminal row. */
  y: number;
}

// Ink strips the leading ESC from CSI sequences before handing `input` to
// useInput. Some terminals also emit the decimal-only rxvt form, and ConPTY can
// coalesce several reports into one input chunk.
const MOUSE_SEQUENCE_SOURCE = String.raw`(?:\x1b)?\[<?(\d+);(\d+);(\d+)([Mm])`;
const MOUSE_SEQUENCE_PATTERN = new RegExp(MOUSE_SEQUENCE_SOURCE, "g");
const SINGLE_MOUSE_PATTERN = new RegExp(`^${MOUSE_SEQUENCE_SOURCE}$`);
// Corrupted ConPTY reports can lose one field or arrive after a valid report.
// Remove those fragments only as part of an otherwise terminal-report-only
// chunk, or alongside a valid mouse report, so ordinary pasted text is kept.
const LOOSE_CONTROL_REPORT_PATTERN = /(?:\x1b)?\[(?:[<>]?[\d;]*\d[\d;]*)[Mm]/g;
const LOOSE_CONTROL_REPORT_ONLY_PATTERN =
  /^(?:(?:\x1b)?\[(?:[<>]?[\d;]*\d[\d;]*)[Mm])+$/;

function toMouseEvent(match: RegExpExecArray): SgrMouseEvent {
  const code = Number(match[1]);
  const release = match[4] === "m";
  const motion = (code & 32) !== 0;

  let button: SgrMouseButton;
  if ((code & 64) !== 0) {
    button = (code & 1) !== 0 ? "wheel-down" : "wheel-up";
  } else {
    switch (code & 3) {
      case 0:
        button = "left";
        break;
      case 1:
        button = "middle";
        break;
      case 2:
        button = "right";
        break;
      default:
        button = "other";
        break;
    }
  }

  return {
    button,
    release,
    motion,
    x: Number(match[2]),
    y: Number(match[3]),
  };
}

export function isMouseSequence(input: string): boolean {
  return input.length > 0 && stripMouseSequences(input).length === 0;
}

export function stripMouseSequences(input: string): string {
  MOUSE_SEQUENCE_PATTERN.lastIndex = 0;
  const withoutKnownReports = input.replace(MOUSE_SEQUENCE_PATTERN, "");
  if (withoutKnownReports !== input) {
    LOOSE_CONTROL_REPORT_PATTERN.lastIndex = 0;
    return withoutKnownReports.replace(LOOSE_CONTROL_REPORT_PATTERN, "");
  }
  return LOOSE_CONTROL_REPORT_ONLY_PATTERN.test(input) ? "" : input;
}

export function parseMouseEvents(input: string): SgrMouseEvent[] {
  MOUSE_SEQUENCE_PATTERN.lastIndex = 0;
  const events: SgrMouseEvent[] = [];
  for (const match of input.matchAll(MOUSE_SEQUENCE_PATTERN)) {
    events.push(toMouseEvent(match));
  }
  return events;
}

export function parseSgrMouse(input: string): SgrMouseEvent | undefined {
  const match = SINGLE_MOUSE_PATTERN.exec(input);
  if (!match) {
    return undefined;
  }
  return toMouseEvent(match);
}
