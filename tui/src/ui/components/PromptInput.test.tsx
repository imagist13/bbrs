import { describe, it, expect, vi } from "vitest";
import { render } from "ink-testing-library";
import { PromptInput } from "./PromptInput";
import { AppActions, AppState } from "../hooks/useAppState";
import { EMPTY_TOKEN_USAGE } from "../tokenUsage";

// Mock AppState and AppActions for testing
const mockAppState: AppState = {
  isLLMGenerating: false,
  sessionId: "test-session",
  messages: [],
  streamingMessages: [],
  toolCalls: [],
  currentApprovalMode: "default" as const,
  tokenUsage: EMPTY_TOKEN_USAGE,
  clearNum: 0,
  mcp: [],
};

const mockAppActions: AppActions = {
  executePrompt: vi.fn(),
  createAbortController: vi.fn(() => new AbortController()),
  startRequest: vi.fn(),
  updateLLMMessage: vi.fn(),
  discardStreamingMessage: vi.fn(),
  abort: vi.fn(),
  setLLMGenerating: vi.fn(),
  setError: vi.fn(),
  addToolCall: vi.fn(),
  updateToolCall: vi.fn(),
  completeToolCall: vi.fn(),
  cycleApprovalMode: vi.fn(),
  addCommandCall: vi.fn(),
  completeCommandCall: vi.fn(),
  clearSession: vi.fn(),
  updateTokenUsage: vi.fn(),
  syncTokenUsage: vi.fn(),
  addCompactionNotice: vi.fn(),
  updateMCPServer: vi.fn(),
};

const mockOnExit = vi.fn();
const mockOnExecuteCommand = vi.fn();

describe("PromptInput - Comprehensive Tests", () => {
  describe("Basic Input Functionality", () => {
    it("should render with placeholder initially", () => {
      const { lastFrame } = render(
        <PromptInput
          onSubmit={vi.fn()}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          placeholder="Type your prompt"
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );
      expect(lastFrame()).toContain("Type your prompt");
    });

    it("should handle character input correctly", async () => {
      const onSubmit = vi.fn();
      const { stdin, lastFrame } = render(
        <PromptInput
          onSubmit={onSubmit}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      // Type a single character
      stdin.write("h");
      await new Promise((resolve) => setTimeout(resolve, 10));

      // Component should handle input and display the character
      expect(lastFrame()).toBeDefined();
      expect(lastFrame()).toContain("h");
    });

    it("should handle multiple characters", async () => {
      const onSubmit = vi.fn();
      const { stdin, lastFrame } = render(
        <PromptInput
          onSubmit={onSubmit}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      // Type multiple characters
      stdin.write("hello");
      await new Promise((resolve) => setTimeout(resolve, 10));

      // Component should handle multiple characters
      expect(lastFrame()).toBeDefined();
      expect(lastFrame()).toContain("hello");
    });
  });

  describe("Bulk Paste Handling", () => {
    it("should handle bulk paste without crashing", async () => {
      const onSubmit = vi.fn();
      const { stdin, lastFrame } = render(
        <PromptInput
          onSubmit={onSubmit}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      // Simulate bulk paste of a code block
      const code = "function test() { return 'hello'; }";
      stdin.write(code);
      await new Promise((resolve) => setTimeout(resolve, 10));

      // Component should handle paste and display the code
      expect(lastFrame()).toContain("function test()");
    });
  });

  describe("@mention Functionality", () => {
    it("should handle @mention input without crashing", async () => {
      const onSubmit = vi.fn();
      const { stdin, lastFrame } = render(
        <PromptInput
          onSubmit={onSubmit}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      // Type @mention
      stdin.write("help @src/");
      await new Promise((resolve) => setTimeout(resolve, 10));

      // Should handle @mention input and display the text
      expect(lastFrame()).toContain("help @src/");
    });

    it("should handle ESC key in mention mode", async () => {
      const onSubmit = vi.fn();
      const { stdin, lastFrame } = render(
        <PromptInput
          onSubmit={onSubmit}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      // Type @ to trigger mention mode
      // Note: Must input @ separately to properly trigger mentionMode state
      // Inputting "@src/" in one call doesn't trigger the @ character detection
      stdin.write("@");
      await new Promise((resolve) => setTimeout(resolve, 10));
      stdin.write("src/");
      stdin.write("\u001b"); // ESC key
      await new Promise((resolve) => setTimeout(resolve, 10));

      // Should handle ESC and still display the input
      expect(lastFrame()).toBeDefined();
      expect(lastFrame()).toContain("@src/");
    });
  });

  describe("Text Navigation and Editing", () => {
    it("should handle cursor navigation without crashing", async () => {
      const onSubmit = vi.fn();
      const { stdin, lastFrame } = render(
        <PromptInput
          onSubmit={onSubmit}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      // Type some text then use cursor keys
      stdin.write("hello");
      stdin.write("\u001b[D"); // Left arrow
      stdin.write("\u001b[C"); // Right arrow
      await new Promise((resolve) => setTimeout(resolve, 10));

      // Should handle navigation and display the text
      expect(lastFrame()).toContain("hello");
    });

    it("should handle form submission", () => {
      const onSubmit = vi.fn();
      const { stdin } = render(
        <PromptInput
          onSubmit={onSubmit}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      // Type text and submit
      stdin.write("test message");
      stdin.write("\r"); // Enter key

      // Should trigger submission
      expect(onSubmit).toHaveBeenCalledWith("test message");
    });
  });

  describe("Edge Cases", () => {
    it("should handle empty input correctly", () => {
      const onSubmit = vi.fn();
      const { lastFrame } = render(
        <PromptInput
          onSubmit={onSubmit}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          placeholder="Enter your command"
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      // Should show placeholder when empty
      expect(lastFrame()).toContain("Enter your command");
    });

    it("should handle special characters without crashing", async () => {
      const onSubmit = vi.fn();
      const { stdin, lastFrame } = render(
        <PromptInput
          onSubmit={onSubmit}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      // Paste text with special characters
      stdin.write("Hello! @#$%^&*()");
      await new Promise((resolve) => setTimeout(resolve, 10));

      // Should handle special characters and display them
      expect(lastFrame()).toContain("Hello! @#$%^&*()");
    });

    it("ignores terminal mouse reports instead of inserting them into the prompt", async () => {
      const { stdin, lastFrame } = render(
        <PromptInput
          onSubmit={vi.fn()}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      stdin.write("ok");
      stdin.write("\x1b[<0;12;5M");
      await new Promise((resolve) => setTimeout(resolve, 10));

      expect(lastFrame()).toContain("ok");
      expect(lastFrame()).not.toContain("0;12;5");
    });

    it("ignores coalesced and decimal-only mouse reports", async () => {
      const { stdin, lastFrame } = render(
        <PromptInput
          onSubmit={vi.fn()}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      stdin.write("keep");
      stdin.write("[555555;20;20M[444444;46;8M[;40;28M[21;27m[65;10;12M");
      await new Promise((resolve) => setTimeout(resolve, 10));

      expect(lastFrame()).toContain("keep");
      expect(lastFrame()).not.toContain("555555");
      expect(lastFrame()).not.toContain("444444");
      expect(lastFrame()).not.toContain("21;27");
    });

    it("moves and deletes by code point so surrogate pairs stay intact", async () => {
      const onSubmit = vi.fn();
      const { stdin } = render(
        <PromptInput
          onSubmit={onSubmit}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );

      stdin.write("a😀b");
      stdin.write("\x7f"); // backspace removes "b"
      stdin.write(String.fromCharCode(27) + "[D"); // left arrow skips the emoji
      stdin.write("X");
      stdin.write("\r");
      await new Promise((resolve) => setTimeout(resolve, 10));

      expect(onSubmit).toHaveBeenCalledWith("aX😀");
    });

    it("shows a transient notice message in the help bar", () => {
      const { lastFrame } = render(
        <PromptInput
          onSubmit={vi.fn()}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
          notice="Copied code block (3 lines)"
        />,
      );
      expect(lastFrame()).toContain("Copied code block (3 lines)");
    });

    it("scrolls the prompt box internally for long multi-line input", async () => {
      const { stdin, lastFrame } = render(
        <PromptInput
          onSubmit={vi.fn()}
          onExit={mockOnExit}
          cwd={process.cwd()}
          onCycleApprovalMode={() => {}}
          state={mockAppState}
          actions={mockAppActions}
          onExecuteCommand={mockOnExecuteCommand}
        />,
      );
      const pasted = Array.from(
        { length: 10 },
        (_, index) => `line ${index + 1}`,
      ).join("\n");
      stdin.write(pasted);
      await new Promise((resolve) => setTimeout(resolve, 20));
      const frame = lastFrame() ?? "";
      expect(frame).toContain("more lines");
      expect(frame).toContain("line 10");
      expect(frame).not.toContain("line 1\n");
    });
  });
});
