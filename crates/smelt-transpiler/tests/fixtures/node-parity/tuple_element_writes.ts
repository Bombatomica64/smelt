// A write to an element of a tuple reaches the field, list or record that holds
// the tuple.
function report(label: string, run: () => unknown): void {
  try { console.log(label, "value", String(run())); }
  catch (error) { console.log(label, (error as Error).name, (error as Error).message); }
}
class Pair { pair: [number, string] = [1, "x"]; nested: { at: [number, number] } = { at: [0, 0] }; opt?: [number, number]; both: [number, number] | null | undefined; deep: [[number, number], string] = [[1, 2], "d"]; }
report("tuple field", () => { const p = new Pair(); p.pair[0] = 5; p.pair[1] = "y"; p.pair[0] += 2; p.pair[0]++; return p.pair.join(); });
report("tuple nested field", () => { const p = new Pair(); p.nested.at[1] = 4; return p.nested.at.join(); });
report("tuple in tuple", () => { const p = new Pair(); p.deep[0][1] = 9; return p.deep[0].join() + p.deep[1]; });
report("tuple optional field", () => { const p = new Pair(); p.opt = [1, 2]; p.opt[0] = 7; return p.opt.join(); });
report("tuple both", () => { const p = new Pair(); p.both = [1, 2]; p.both[0] = 7; p.both![1] += 1; return p.both.join(); });
report("tuple asserted", () => { const p = new Pair(); p.opt = [1, 2]; p.opt![1] = 8; return p.opt!.join(); });
report("tuple in list", () => { const xs: [number, string][] = [[1, "a"], [2, "b"]]; xs[1][0] = 6; return xs[1].join(); });
report("tuple in record", () => { const r: Record<string, [number, number]> = { k: [1, 2] }; r["k"][0] = 3; return r["k"].join(); });
report("tuple local", () => { const t: [number, number] = [1, 2]; t[0] = 3; return t.join(); });
