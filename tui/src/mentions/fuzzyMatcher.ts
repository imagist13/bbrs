/**
 * Fuzzy search matcher for file paths using fuzzysort library
 *
 * This module provides fuzzy matching for file paths to support autocomplete.
 * It limits results to 20 items for performance in large projects.
 */

import Fuzzysort from "fuzzysort";

import { FileEntry } from "./types";

/**
 * Maximum number of results to return for performance
 * In large projects with thousands of files, limiting results improves UX
 */
const MAX_RESULTS = 20;

/**
 * Minimum score threshold for fuzzy matching
 * Results with scores below this are filtered out
 * Lower scores = worse matches
 */
const MIN_SCORE = -10000;

interface PreparedEntry {
  entry: FileEntry;
  target: ReturnType<typeof Fuzzysort.prepare>;
}

const preparedCache = new WeakMap<FileEntry[], PreparedEntry[]>();

function getPreparedEntries(entries: FileEntry[]): PreparedEntry[] {
  const cached = preparedCache.get(entries);
  if (cached) {
    return cached;
  }
  const prepared = entries.map((entry) => ({
    entry,
    target: Fuzzysort.prepare(entry.path),
  }));
  preparedCache.set(entries, prepared);
  return prepared;
}

function displayEntry(entry: FileEntry): FileEntry {
  // Add trailing slash to directories for clear indication
  if (entry.type === "directory" && !entry.path.endsWith("/")) {
    return { ...entry, path: entry.path + "/" };
  }
  return entry;
}

/**
 * Perform fuzzy search on file entries
 *
 * Targets are prepared once per entries array and reused across keystrokes,
 * which keeps large repositories responsive during autocomplete.
 *
 * @param query - The search query (e.g., "src/util" or "uti")
 * @param entries - Array of file entries to search through
 * @returns Array of matched results, sorted by relevance (best matches first)
 *
 * @example
 * ```ts
 * const entries = [
 *   { path: 'src/utils/helper.ts', type: 'file', size: 1024 },
 *   { path: 'src/components/Button.tsx', type: 'file', size: 2048 }
 * ];
 * const results = fuzzyMatch('util', entries);
 * // Returns: [{ entry: { path: 'src/utils/helper.ts', ... }, score: 100, highlight: '...' }]
 * ```
 */
export function fuzzyMatch(query: string, entries: FileEntry[]): FileEntry[] {
  if (!query || query.trim().length === 0) {
    // No query = return first N files
    return entries.slice(0, MAX_RESULTS).map(displayEntry);
  }

  const prepared = getPreparedEntries(entries);

  // Perform fuzzy search
  const results = Fuzzysort.go(query, prepared, {
    key: "target",
    limit: MAX_RESULTS,
    threshold: MIN_SCORE,
  });

  // Transform fuzzysort results to our format
  return results.map((result) => displayEntry(result.obj.entry));
}
