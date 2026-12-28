import { both } from "./both.ts";
import { log, seen } from "./log.ts";
import * as NS from "./both.ts";
import { take } from "./take.ts";
log("main " + both);
const r = import("./root.ts");
log("sync");
const root = await r;
const four = await root.nested();
log("four " + four.four);
const same = await import("./both.ts");
log("same " + (same === NS) + same.both);
if (seen.length > 1000) await import("./d5.ts");
const e1 = import("./reject.ts").catch((e: unknown) => e);
const e2 = import("./reject.ts").catch((e: unknown) => e);
log("kept " + ((await e1) === (await e2)));
await new Promise((res) => setTimeout(res, 20));
log("total " + seen.length);

async function attempt(label: string): Promise<unknown> {
  try {
    const m = await import("./bad.ts");
    console.log("no", m.x);
    return undefined;
  } catch (error) {
    console.log(label, error instanceof RangeError, (error as Error).message);
    return error;
  }
}
async function viaImporter(): Promise<unknown> {
  try { await import("./uses-bad.ts"); return undefined; } catch (error) { return error; }
}
const a = await attempt("first");
const b = await attempt("second");
const c = await viaImporter();
console.log(a === b, b === c);

const p1 = import("./tla.ts");
const q1 = import("./tla.ts");
console.log("two promises", p1 === q1);
const [x, y] = await Promise.all([p1, q1]);
console.log(x.value, y.value, x === y);
const cyc = await import("./cycle-a.ts");
console.log(cyc.a, cyc.fromB());

const seenEarly = await import("./self-seen.ts");
console.log(take(seenEarly), seenEarly.tail(), seenEarly.late);
