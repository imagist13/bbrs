import { isProtocolEvent, type ProtocolEvent } from "./generated";

export type DecodeItem =
  | {
      ok: true;
      event: ProtocolEvent;
      line: number;
    }
  | {
      ok: false;
      error: string;
      line: number;
    };

export class NdjsonDecoder {
  private buffer = "";
  private lineNumber = 0;

  feed(chunk: string): DecodeItem[] {
    this.buffer += chunk;
    const lines = this.buffer.split("\n");
    this.buffer = lines.pop() ?? "";

    return lines.map((line) => this.decodeLine(line));
  }

  finish(): DecodeItem[] {
    if (this.buffer.trim().length === 0) {
      this.buffer = "";
      return [];
    }

    const result = this.decodeLine(this.buffer);
    this.buffer = "";
    return [result];
  }

  private decodeLine(rawLine: string): DecodeItem {
    this.lineNumber += 1;
    const line = rawLine.endsWith("\r") ? rawLine.slice(0, -1) : rawLine;

    if (line.trim().length === 0) {
      return { ok: false, error: "empty protocol line", line: this.lineNumber };
    }

    try {
      const value: unknown = JSON.parse(line);
      if (!isProtocolEvent(value)) {
        return { ok: false, error: "message is not a protocol event", line: this.lineNumber };
      }
      return { ok: true, event: value, line: this.lineNumber };
    } catch (error) {
      const detail = error instanceof Error ? error.message : String(error);
      return { ok: false, error: detail, line: this.lineNumber };
    }
  }
}
