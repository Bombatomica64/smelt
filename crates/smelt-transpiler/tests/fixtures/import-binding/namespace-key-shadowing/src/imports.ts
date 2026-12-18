import * as M from "./m.ts";
import * as path from "node:path";
import { posix } from "node:path";
import { localDone } from "./local.ts";
console.log(localDone);
class Local { w = 2; }
function reduced(M: number[]): number { return M.reduce((a, b) => a + b, 0); }
function mapped(M: number[]): number[] { return M.map((x) => x * 10); }
function joined(path: string[]): string { return path.join("-"); }
function joinedPosix(posix: string[]): string { return posix.join("+"); }
function isBox(M: { Box: typeof Local }, x: unknown): boolean { return x instanceof M.Box; }
console.log(M.reduce([1, 2]), reduced([1, 2, 3]));
console.log(M.map([1], (x) => x + 1), mapped([1, 2]));
console.log(path.join("a", "b"), joined(["x", "y"]), posix.join("c", "d"), joinedPosix(["z", "w"]));
console.log(isBox({ Box: Local }, new Local()), new M.Box() instanceof M.Box);
export const importsDone = "importsDone";
