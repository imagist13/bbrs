export const MOUSE_ENABLE_SEQUENCE = "\x1b[?1000h\x1b[?1006h";
export const MOUSE_DISABLE_SEQUENCE = "\x1b[?1000l\x1b[?1006l";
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
// useInput, so accept both the raw sequence and Ink's normalized form.
const SGR_MOUSE_PATTERN = /^(?:\x1b)?\[<(\d+);(\d+);(\d+)([Mm])$/;

export function isMouseSequence(input: string): boolean {
  return SGR_MOUSE_PATTERN.test(input);
}

export function parseSgrMouse(input: string): SgrMouseEvent | undefined {
  const match = SGR_MOUSE_PATTERN.exec(input);
  if (!match) {
    return undefined;
  }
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
