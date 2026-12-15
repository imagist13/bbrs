export const lightTheme = {
  brand: "#fc6e08",
  accent: "#0066cc",
  logo: "#1e40af",
  secondary: "#999",
  success: "#27ae60",
  error: "#e74c3c",
  warning: "#f39c12",
  diff: {
    added: "#7bed9f",
    removed: "#ffa8a8",
    wordHighlight: "#fff3bf",
  },
};

const darkTheme = {
  brand: "#fc6e08",
  accent: "#4dabf7",
  logo: "#1e40af",
  secondary: "#b0b0b0",
  success: "#51cf66",
  error: "#ff6b6b",
  warning: "#ffd43b",
  diff: {
    added: "#a0e9aa",
    removed: "#ffb8b8",
    wordHighlight: "#5a4a2a",
  },
};

/**
 * Get current theme based on global configuration
 */
export function getCurrentTheme() {
  return darkTheme;
}
