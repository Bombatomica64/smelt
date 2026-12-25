// A getter of a record of untyped values that throws, read in every way inside a `try`.
const bag: Record<string, unknown> = { get bad(): number { throw new Error("bad"); }, ok: 1 };
const key: string = "bad";
try { const v = bag.bad; console.log(v); } catch (e) { console.log("caught 1", String(e)); }
try { const v = bag[key]; console.log(v); } catch (e) { console.log("caught 2", String(e)); }
try { console.log(bag["bad"]); } catch (e) { console.log("caught 3", String(e)); }
function take(from: Record<string, unknown>): string { try { return typeof from.bad; } catch { return "caught 4"; } }
console.log(take(bag), take({ bad: 2 }), take({}));
try { const { bad } = bag; console.log(bad); } catch (e) { console.log("caught 5", String(e)); }
const maybe: Record<string, unknown> | undefined = Math.random() > 2 ? undefined : bag;
try { console.log(maybe?.bad); } catch (e) { console.log("caught 6", String(e)); }
try { console.log(Object.values(bag)); } catch (e) { console.log("caught 7", String(e)); }
try { const copy = { ...bag }; console.log(copy); } catch (e) { console.log("caught 8", String(e)); }
let runs = 0;
const counted: Record<string, unknown> = { get n(): number { runs += 1; if (runs > 2) throw new Error("tired"); return runs; } };
for (let i = 0; i < 4; i++) {
  try { if (counted.n === 2) console.log("two", counted.n); else console.log("other"); } catch (e) { console.log("caught", String(e), runs); }
}
const store: Record<string, unknown> = { set s(v: unknown) { throw new Error("no " + String(v)); }, get only(): number { return 1; } };
try { store.s = 4; console.log("written"); } catch (e) { console.log("caught 9", String(e)); }
try { store.only = 4; console.log("written"); } catch (e) { console.log("caught 10", String(e)); }
console.log(bag.ok, runs);
export {};
