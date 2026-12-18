import fs from "fs/promises";
import os from "os";
import path from "path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";

import { FileScanner } from "./scanner";

let root = "";

beforeEach(async () => {
  root = await fs.mkdtemp(path.join(os.tmpdir(), "bbrs-scanner-"));
  await fs.mkdir(path.join(root, "src"), { recursive: true });
  await fs.mkdir(path.join(root, ".git"), { recursive: true });
  await fs.writeFile(
    path.join(root, "src", "first.ts"),
    "export const a = 1;\n",
  );
  await fs.writeFile(path.join(root, ".git", "config"), "ignored\n");
});

afterEach(async () => {
  await fs.rm(root, { recursive: true, force: true });
});

describe("FileScanner caching", () => {
  it("serves a cached scan until forceRefresh is requested", async () => {
    const scanner = new FileScanner();
    const first = await scanner.scan(root);
    expect(
      first.some((entry) => entry.path === path.join("src", "first.ts")),
    ).toBe(true);
    expect(first.some((entry) => entry.path.includes(".git"))).toBe(false);

    await fs.writeFile(
      path.join(root, "src", "second.ts"),
      "export const b = 2;\n",
    );

    const cached = await scanner.scan(root);
    expect(cached).toBe(first);
    expect(cached.some((entry) => entry.path.endsWith("second.ts"))).toBe(
      false,
    );

    const refreshed = await scanner.scan(root, { forceRefresh: true });
    expect(refreshed).not.toBe(first);
    expect(refreshed.some((entry) => entry.path.endsWith("second.ts"))).toBe(
      true,
    );
  });

  it("deduplicates concurrent scans for the same root", async () => {
    const scanner = new FileScanner();
    const [a, b] = await Promise.all([scanner.scan(root), scanner.scan(root)]);
    expect(a).toBe(b);
  });

  it("clearCache forces the next scan to walk the filesystem again", async () => {
    const scanner = new FileScanner();
    const first = await scanner.scan(root);
    await fs.writeFile(path.join(root, "src", "third.ts"), "export {};\n");
    scanner.clearCache();
    const second = await scanner.scan(root);
    expect(second).not.toBe(first);
    expect(second.some((entry) => entry.path.endsWith("third.ts"))).toBe(true);
  });
});
