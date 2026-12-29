// An early exit calls the iterator's `return()` once; running out of items does not.
let opened = 0, closed = 0;
function counter(last: number): any {
  return { [Symbol.iterator]() { opened += 1; let n = 0; return {
    next() { n += 1; return { value: n, done: n > last }; },
    return() { closed += 1; return { value: undefined, done: true }; },
  }; } };
}
function report(name: string): void { console.log(name, opened, closed); opened = 0; closed = 0; }
function byBreak(v: any): void { for (const x of v) if (x === 2) break; }
function byReturn(v: any): number { for (const x of v) { if (x === 2) return x; } return 0; }
function byThrow(v: any): void { for (const x of v) if (x === 2) throw new Error("two"); }
function toEnd(v: any): number { let sum = 0; for (const x of v) { if (x === 2) continue; sum += x; } return sum; }
function nested(v: any): number { let steps = 0; outer: for (const x of v) { for (const y of v) { steps += 1; if (y === 2) continue outer; if (x === 3) break outer; } } return steps; }
function asUnknown(v: unknown): void { for (const x of v as Iterable<number>) if (x === 2) break; }
function inFinally(v: any): string { try { for (const x of v) { if (x === 2) return "left"; } } finally { console.log("finally", closed); } return "end"; }
byBreak(counter(5)); report("break");
console.log(byReturn(counter(5))); report("return");
try { byThrow(counter(5)); } catch (e) { console.log((e as Error).message); } report("throw");
console.log(toEnd(counter(4))); report("end");
console.log(nested(counter(5))); report("nested");
asUnknown(counter(5)); report("unknown");
console.log(inFinally(counter(5))); report("finally");
byBreak(counter(1)); report("short");
const angry: any = { [Symbol.iterator]() { return { next() { throw new Error("next failed"); }, return() { closed += 1; return {}; } }; } };
try { byBreak(angry); } catch (e) { console.log((e as Error).message); } report("next throws");
const bare: any = { [Symbol.iterator]() { let n = 0; return { next() { n += 1; return { value: n, done: false }; } }; } };
byBreak(bare); report("no return method");
