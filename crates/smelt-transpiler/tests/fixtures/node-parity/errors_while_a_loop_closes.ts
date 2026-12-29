// The error a loop throws when its body and its iterator's `return()` both do.
const angry = (): any => ({
  [Symbol.iterator]() {
    let at = 0;
    return {
      next() { return { value: ++at, done: at > 3 }; },
      return() { console.log("return"); throw new Error("from return"); },
    };
  },
});
const text = (run: () => unknown): void => {
  try { console.log("gave", run()); } catch (error) { console.log("threw", (error as Error).message); }
};
text(() => { for (const x of angry()) throw new Error("body " + x); });
text(() => { for (const x of angry()) if (x === 2) break; return "after"; });
text(() => { for (const x of angry()) return x; });
text(() => { let sum = 0; for (const x of angry()) { if (x === 1) continue; sum += x; } return sum; });
text(() => { for (const x of angry()) { try { throw new Error("inner " + x); } catch (error) { console.log((error as Error).message); } } return "caught"; });
text(() => { for (const x of angry()) for (const y of angry()) throw new Error("nested " + x + y); });
text(() => { outer: for (const x of angry()) for (const y of [1]) { if (x + y === 2) break outer; } return "left"; });
function* closing(name: string): Generator<number> { try { yield 1; yield 2; } finally { console.log("closed", name); if (name !== "calm") throw new Error("finally " + name); } }
text(() => { for (const x of closing("typed")) throw new Error("body " + x); });
text(() => { for (const x of closing("left")) return x; });
text(() => { for (const x of closing("calm")) throw new RangeError("range " + x); });
const failing: any = { [Symbol.iterator]() { return { next() { throw new Error("from next"); }, return() { console.log("never"); return {}; } }; } };
text(() => { for (const x of failing) return x; });
const kept = new Error("same");
text(() => { try { for (const _ of angry()) throw kept; } catch (error) { return error === kept; } return false; });
text(() => { try { for (const x of angry()) throw "text " + x; } catch (error) { return error; } return false; });
text(() => { try { for (const x of closing("finally")) throw new Error("body " + x); } finally { console.log("outer finally"); } });
function* relay(source: any): Generator<number> { for (const x of source) yield x; }
text(() => { for (const x of relay(angry())) if (x === 1) break; return "relayed"; });
text(() => { for (const x of relay(closing("calm"))) throw new Error("relay " + x); });
async function* slow(name: string): AsyncGenerator<number> { try { yield 1; } finally { console.log("closed", name); throw new Error("async " + name); } }
async function later(run: () => Promise<unknown>): Promise<void> {
  try { console.log("gave", await run()); } catch (error) { console.log("threw", (error as Error).message); }
}
async function main(): Promise<void> {
  await later(async () => { for await (const x of slow("body")) throw new Error("body " + x); });
  await later(async () => { for await (const x of slow("break")) { console.log(x); break; } return 0; });
  await later(async () => { for (const x of angry()) { await Promise.resolve(); throw new Error("awaited " + x); } });
}
main().then(() => console.log("done"));
