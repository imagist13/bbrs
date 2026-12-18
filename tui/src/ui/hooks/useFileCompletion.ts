/**
 * React hook for file autocomplete with fuzzy search
 *
 * This hook integrates file scanning and fuzzy matching to provide
 * autocomplete suggestions for @mention file paths.
 */

import { useCallback, useEffect, useMemo, useRef, useState } from "react";

import { fuzzyMatch } from "../../mentions/fuzzyMatcher";
import { fileScanner } from "../../mentions/scanner";
import { FileEntry } from "../../mentions/types";

/** Debounce fuzzy matching so rapid typing does not rescore the whole repo. */
const QUERY_DEBOUNCE_MS = 80;

export interface UseFileCompletionOptions {
  /**
   * Current working directory to scan files from
   */
  cwd: string;

  /**
   * Current search query (e.g., the text after @ symbol)
   */
  query: string;

  /**
   * Whether the autocomplete is active (e.g., cursor is in a mention)
   */
  enabled: boolean;

  /**
   * Maximum number of suggestions to return
   * @default 20
   */
  maxResults?: number;
}

export interface UseFileCompletionResult {
  /**
   * Array of matched file entries sorted by relevance
   */
  suggestions: FileEntry[];

  /**
   * Whether files are currently being scanned
   */
  isLoading: boolean;

  /**
   * Error message if scanning failed
   */
  error: string | null;

  /**
   * Total number of files available in the project
   */
  totalFiles: number;

  /**
   * Manually trigger a rescan (e.g., when files change)
   */
  refresh: () => void;
}

/**
 * Hook for file autocomplete with fuzzy search
 *
 * @example
 * ```tsx
 * function PromptInput() {
 *   const [input, setInput] = useState('');
 *   const [cursorPos, setCursorPos] = useState(0);
 *
 *   const mention = detectMentionAtCursor(input, cursorPos);
 *
 *   const completion = useFileCompletion({
 *     cwd: process.cwd(),
 *     query: mention?.prefix || '',
 *     enabled: mention?.isInMention || false,
 *   });
 *
 *   if (completion.suggestions.length > 0) {
 *     return <FileSelector suggestions={completion.suggestions} />;
 *   }
 * }
 * ```
 */
export function useFileCompletion(
  options: UseFileCompletionOptions,
): UseFileCompletionResult {
  const { cwd, query, enabled, maxResults = 20 } = options;

  const [allFiles, setAllFiles] = useState<FileEntry[]>([]);
  const [isLoading, setIsLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [scanTrigger, setScanTrigger] = useState(0);
  const [debouncedQuery, setDebouncedQuery] = useState(query);
  const forceRefreshRef = useRef(false);

  /**
   * Scan files when component mounts or when refresh is called
   */
  useEffect(() => {
    if (!enabled) {
      return;
    }

    let cancelled = false;
    const forceRefresh = forceRefreshRef.current;
    forceRefreshRef.current = false;

    const scanFiles = async () => {
      setIsLoading(true);
      setError(null);

      try {
        const entries = await fileScanner.scan(cwd, { forceRefresh });
        if (!cancelled) {
          setAllFiles(entries);
        }
      } catch (err) {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "Failed to scan files");
        }
      } finally {
        if (!cancelled) {
          setIsLoading(false);
        }
      }
    };

    scanFiles();

    return () => {
      cancelled = true;
    };
  }, [cwd, enabled, scanTrigger]);

  /**
   * Debounce query changes; clearing the query applies immediately so closing
   * the mention context does not wait for the timer.
   */
  useEffect(() => {
    if (!enabled) {
      return;
    }
    if (query.length === 0) {
      setDebouncedQuery("");
      return;
    }
    const timer = setTimeout(() => setDebouncedQuery(query), QUERY_DEBOUNCE_MS);
    return () => clearTimeout(timer);
  }, [enabled, query]);

  /**
   * Perform fuzzy matching on the scanned files
   * Memoized to avoid re-calculating on every render
   *
   * For directories, adds trailing slash to path for clear folder indication
   */
  const suggestions = useMemo(() => {
    if (!enabled || allFiles.length === 0) {
      return [];
    }

    const matches = fuzzyMatch(debouncedQuery, allFiles);

    return matches.slice(0, maxResults);
  }, [enabled, allFiles, debouncedQuery, maxResults]);

  /**
   * Manual refresh function to re-scan files
   */
  const refresh = useCallback(() => {
    forceRefreshRef.current = true;
    setScanTrigger((prev) => prev + 1);
  }, []);

  return {
    suggestions,
    isLoading,
    error,
    totalFiles: allFiles.length,
    refresh,
  };
}
