// A caught value asserted to be an error, which it need not be.
function get(k: number): number { if (k === 0) throw "text"; if (k === 1) throw { message: "own" }; if (k === 2) throw new Error("err"); return k; }
for (const k of [0, 1, 2]) {
  try { get(k); } catch (e) {
    console.log((e as Error).message, (e as Error).name);
    const err = e as Error; console.log(err.message);
    console.log(`m: ${(e as Error).message}`);
    if ((e as Error).message === "err") console.log("matched");
  }
}
const p = new Error("p"); console.log("cause" in p, "stack" in p, "message" in p, "name" in p, "toString" in p, "nothing" in p);
function show(e: Error): void { console.log(e.message, `<${e.message}>`); }
try { get(0); } catch (e) { show(e as Error); }
void (async () => { throw "later"; })().catch((e: Error) => { console.log(e.message, e.message === undefined); });
function half(n: number): number { if (n % 2 !== 0) throw new Error("odd " + n); return n / 2; }
try { half(3); } catch (e) { if (e instanceof Error) console.log(e.message, e.message === "odd 3"); }
