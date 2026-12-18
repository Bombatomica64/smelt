namespace M { export let shown = 3; }
import { namedDone } from "./named.ts";
console.log(namedDone);
console.log(M.shown, M["shown"], M[`shown`]);
const key = "shown";
console.log(M[key]);
M["shown"] = 4;
M[`shown`] += 1;
M[key]++;
console.log(M.shown);
function idx(M: Record<string, number>): number | undefined { return M["shown"]; }
console.log(idx({ shown: 77 }), idx({}));
function put(M: Record<string, number>): Record<string, number> { M["shown"] = 1; M[`fresh`] = 2; return M; }
console.log(put({}));
function bump(M: Record<string, number>): number { let M2 = M; M2["shown"] += 1; return M2["shown"]; }
console.log(bump({ shown: 77 }));
function local(): number | undefined { const M: Record<string, number> = { other: 1 }; M["shown"] = 5; return M["shown"]; }
console.log(local());
try { throw { shown: 77 }; } catch (M: any) { console.log(M["shown"], M["missing"]); M["shown"] = 6; console.log(M["shown"]); }
for (const M of [{ shown: 70 }, { shown: 71 }] as Record<string, number>[]) { console.log(M["shown"]); }
function destructured({ M }: { M: Record<string, number> }): number | undefined { return M["shown"]; }
console.log(destructured({ M: {} }), destructured({ M: { shown: 9 } }));
const arrow = (M: Record<string, number>): number | undefined => M[`shown`];
console.log(arrow({}), arrow({ shown: 8 }));
function innerFn(): number { function M(): void {} const g = M as unknown as Record<string, number>; g["shown"] = 4; return g["shown"]; }
console.log(innerFn());
function innerClass(): number { class M { static shown = 77; } M["shown"] = M["shown"] + 1; return M["shown"]; }
console.log(innerClass());
function keyed(M: Record<string, number>): number | undefined { const key = "shown"; return M[key]; }
console.log(keyed({}), keyed({ shown: 3 }));
export const localDone = "localDone";
