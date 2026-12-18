import { useInput } from "ink";
import { useEffectEvent } from "use-effect-event";

import { stripMouseSequences } from "../mouse";

/**
 * Drop-in `useInput` that keeps the stdin listener registered across renders.
 *
 * Ink's `useInput` lists `inputHandler` in its effect dependencies, so a new
 * handler identity on every render tears down and re-registers the stdin
 * listener on every keystroke. Wrapping the handler in `useEffectEvent` keeps
 * the identity stable while the callback still observes the latest closures.
 */
export function useStableInput(
  handler: Parameters<typeof useInput>[0],
  options?: Parameters<typeof useInput>[1],
): void {
  const stableHandler = useEffectEvent(handler);
  useInput(stableHandler, options);
}

/**
 * Returns true when `input` carries only mouse reports, i.e. no text or key
 * left for the caller to act on. Handles Ink's ESC-stripped CSI form and
 * ConPTY coalesced/split reports.
 */
export function isMouseOnlyInput(input: string): boolean {
  return input.length > 0 && stripMouseSequences(input).length === 0;
}
