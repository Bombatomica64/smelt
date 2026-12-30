// A missing value given to operations that convert it to a number, or to the text of a key.
function get<T, K extends keyof T>(o: T, k: K): T[K] { return o[k]; }
type O = { n: number; s: string; b: boolean };
const miss = {} as O;
const ok: O = { n: 2, s: "t", b: true };
const say = (l: string, f: () => unknown) => { try { console.log(l, f()); } catch (e) { console.log(l, "ERR", (e as Error).name); } };
async function main() {
  for (const [w, o] of [["miss", miss], ["ok", ok]] as [string, O][]) {
    say(w + " splice", () => { const a = [1, 2, 3, 4]; const r = a.splice(get(o, "n"), 1); return [a, r]; });
    say(w + " splice2", () => { const a = [1, 2, 3, 4]; const r = a.splice(1, get(o, "n")); return [a, r]; });
    say(w + " fill", () => [1, 2, 3, 4].fill(9, get(o, "n")));
    say(w + " with", () => [1, 2, 3, 4].with(get(o, "n"), 9));
    say(w + " from", () => [[2, 1, 2].indexOf(2, get(o, "n")), [2, 1, 2].includes(2, get(o, "n")), [2, 1, 2].lastIndexOf(2, get(o, "n"))]);
    say(w + " u8", () => new Uint8Array(get(o, "n")).length);
    say(w + " f64", () => { const a = new Float64Array(3); a.fill(get(o, "n")); a[1] = get(o, "n"); return Array.from(a).join(); });
    say(w + " sub", () => new Uint8Array(4).subarray(get(o, "n")).length);
    say(w + " slice8", () => new Uint8Array(4).slice(get(o, "n")).length);
    say(w + " buf", () => new ArrayBuffer(get(o, "n")).byteLength);
    say(w + " box", () => new Number(get(o, "n")).valueOf());
    say(w + " Number", () => Number(get(o, "n")));
    say(w + " Boolean", () => Boolean(get(o, "n")));
    say(w + " from len", () => Array.from({ length: get(o, "n") }).length);
    say(w + " code", () => String.fromCharCode(get(o, "n")).length);
    say(w + " date", () => new Date(2020, get(o, "n")).getTime() === new Date(2020, 2).getTime());
    say(w + " record", () => { const r: Record<string, number> = { t: 5 }; return [String(get(o, "s") in r), String(r[get(o, "s")]), String(delete r[get(o, "s")]), String(Object.keys(r).length)]; });
    say(w + " numkey", () => { const r: Record<number, number> = { 2: 5 }; return [String(get(o, "n") in r), String(r[get(o, "n")])]; });
    say(w + " list", () => ["a", "b", "c"][get(o, "n")] ?? "none");
    await new Promise<void>((done) => setTimeout(done, get(o, "n")));
    console.log(w, "timer");
  }
}
main();
