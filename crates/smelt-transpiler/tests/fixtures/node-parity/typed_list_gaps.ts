export {};
const text = (e: unknown): string => (e as Error).name + ": " + (e as Error).message;
function num(xs: number[], i: number): string { try { xs[i] = 9; return JSON.stringify(xs); } catch (e) { return text(e) + " " + JSON.stringify(xs); } }
function str(xs: string[], i: number): string { try { xs[i] = "z"; return JSON.stringify(xs); } catch (e) { return text(e) + " " + JSON.stringify(xs); } }
function len(xs: string[], n: number): string { try { xs.length = n; return JSON.stringify(xs); } catch (e) { return text(e) + " " + JSON.stringify(xs); } }
function gen<T>(xs: T[], i: number, v: T): string { try { xs[i] = v; return String(xs.length); } catch (e) { return text(e); } }
function put(xs: number[], i: number): void { xs[i] = 1; }
function outside(xs: number[], i: number): string { try { put(xs, i); return String(xs.length); } catch (e) { return text(e); } }
function any(xs: any[], i: number): string { try { xs[i] = 1; return JSON.stringify(xs); } catch (e) { return text(e); } }
for (const i of [0, 1, 2, 3, 5]) console.log(num([1, 2], i), "|", str(["a", "b"], i), "|", len(["a", "b"], i), "|", gen([1, 2], i, 3), "|", outside([1, 2], i), "|", any([1, 2], i));
console.log(len(["a"], -1), "|", len(["a"], 1.5), "|", len(["a"], NaN));
const made: number[] = new Array(3); made[2] = 5; made[0] = 1; console.log(made.length, made[2]);
const grid: number[][] = []; try { grid[1] = [1]; } catch (e) { console.log(text(e)); } grid[0] = [1]; grid[0][1] = 2; console.log(JSON.stringify(grid));
const back: number[] = [1, 2, 3]; back.length -= 1; console.log(back.length); back.length--; console.log(back.length); const got = (back.length = 0); console.log(got, back.length);
{ const xs = [1, 2, 3, 4]; console.log(xs.length--, --xs.length, (xs.length -= 1), JSON.stringify(xs)); for (; xs.length > 0; xs.length--) console.log("loop", xs.length); xs.push(5, 6); xs.length &&= 1; console.log(JSON.stringify(xs)); try { xs.length += 3; } catch (e) { console.log(text(e)); } try { xs.length++; } catch (e) { console.log(text(e)); } const h = { list: [1, 2, 3] }; h.list.length -= 2; console.log(JSON.stringify(h)); }
