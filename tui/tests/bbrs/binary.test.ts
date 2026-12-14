import path from "node:path";

import { describe, expect, it } from "vitest";

import { resolveBbrsBinary } from "../../src/bbrs/binary";

describe("bundled Buckyball launcher", () => {
  it("uses an explicitly configured engine in development", () => {
    expect(
      resolveBbrsBinary({
        explicit: "/custom/bbrs",
        environment: { BBRS_BIN: "/environment/bbrs" },
        execPath: "/runtime/bun",
      }),
    ).toBe("/custom/bbrs");
  });

  it("finds the internal engine beside a compiled launcher", () => {
    const directory = path.resolve("installed-buckyball");
    const launcher = path.join(
      directory,
      process.platform === "win32" ? "buckyball.exe" : "buckyball",
    );
    const expectedCore = path.join(
      directory,
      process.platform === "win32" ? "buckyball-core.exe" : "buckyball-core",
    );

    expect(
      resolveBbrsBinary({
        execPath: launcher,
        environment: {},
        exists: (candidate) => candidate === expectedCore,
      }),
    ).toBe(expectedCore);
  });

  it("reports a broken installation instead of recursively launching the UI", () => {
    expect(() =>
      resolveBbrsBinary({
        execPath: path.resolve("installed-buckyball", "buckyball"),
        environment: {},
        exists: () => false,
      }),
    ).toThrow(/Cannot find the bundled bbrs engine/);
  });
});
