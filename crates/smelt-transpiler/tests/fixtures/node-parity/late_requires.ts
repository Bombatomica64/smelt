import use from "./use.cts";
console.log("main", use.sum);
let kept: unknown;
for (let i = 0; i < 2; i++) {
  try { await import("./uses-bad.cts"); } catch (e) {
    console.log(e instanceof RangeError, (e as Error).message);
    kept = e;
  }
}
