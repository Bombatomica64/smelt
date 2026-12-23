import { describe, it, expect } from "vitest";
import { chunk } from "./chunk.ts";
import { seen } from "./log.ts";
describe("chunk", () => {
  it("takes the first items", () => {
    expect(chunk([1, 2, 3])).toEqual([1, 2, 7]);
  });
  it("ran each module that does something once, imports first", () => {
    expect(seen()).toBe("log;zero true;first 1;");
  });
});
