import { describe, it, expect } from "vitest";
import { xv } from "./x.ts";
import { total } from "./main.ts";
// The test file imports the program's entry: its modules evaluate in Node's
// order (the file's imports depth-first, each module once), which the test
// prints for the harness to compare with Node.
describe("order", () => {
  it("evaluates imports in order", () => {
    console.log("ACTUAL", total() + xv);
    expect(total().endsWith("!")).toBe(true);
  });
});
