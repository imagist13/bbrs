/** Start index of the code point before `index` (never splits surrogate pairs). */
export function previousCodePointStart(value: string, index: number): number {
  if (index <= 0) {
    return 0;
  }
  if (index >= 2) {
    const low = value.charCodeAt(index - 1);
    const high = value.charCodeAt(index - 2);
    if (low >= 0xdc00 && low <= 0xdfff && high >= 0xd800 && high <= 0xdbff) {
      return index - 2;
    }
  }
  return index - 1;
}

/** End index of the code point starting at `index` (never splits surrogate pairs). */
export function nextCodePointEnd(value: string, index: number): number {
  if (index >= value.length) {
    return value.length;
  }
  const code = value.charCodeAt(index);
  if (code >= 0xd800 && code <= 0xdbff && index + 1 < value.length) {
    const next = value.charCodeAt(index + 1);
    if (next >= 0xdc00 && next <= 0xdfff) {
      return index + 2;
    }
  }
  return index + 1;
}
