import { N } from "./m.ts";
import * as M from "./m.ts";
import { Box, binders, param } from "./local.ts";

// The same binders, shadowing an imported namespace.
function variable(): string { const N = { x: "c" }; return N.x + M.x; }
function caught(): string { try { throw { x: "t" }; } catch (N) { return (N as { x: string }).x; } }
function looped(): string { let r = ""; for (const N of [{ x: "l" }]) { r += N.x; } return r; }
function destructured(): string { const { N, M } = { N: { x: "d" }, M: { x: "e" } }; return N.x + M.x; }
function inner(): string { function N(): string { return "f"; } return N(); }
function innerClass(): string { class N { static x = "k"; } class M { static x = "j"; } return N.x + M.x; }
function params(N: { x: string }, M: { N: { x: string } }): string { return N.x + M.N.x; }

console.log(param({ x: "q", f: () => "r" }), binders());
console.log(variable(), caught(), looped(), destructured(), inner(), innerClass());
console.log(params({ x: "q" }, { N: { x: "r" } }), N.x, M.N.x, M.x);
console.log(Box.make(5));
