function t<T>(s: string, v: T): T {
  console.log("ev", s);
  return v;
}
function two(a: string, b?: number, c: number = 7): string {
  return `${a}|${b}|${c}`;
}
const nums = (): number[] => t("nums", [1, 2]);
console.log(two(t("first", "a"), ...nums()));
function rest(a: string, b?: number, ...r: number[]): string {
  return `${a}|${b}|${r.join()}|${r.length}`;
}
console.log(rest(t("head", "h"), ...nums(), t("tail", 9)));
console.log(rest("z", ...([] as number[])), rest("z", ...[4], 5, ...[6, 7]));
class G {
  k = 3;
  *m(a = t("m", 1), b = this.k) {
    yield a + b + this.k;
    yield arguments.length;
  }
}
const g = new G().m();
console.log("made");
console.log([...g]);
function* boom(a: number = t("boom", 1) > 0 ? fail() : 1) {
  yield a;
}
function fail(): number {
  throw new Error("at call");
}
try {
  boom();
  console.log("no");
} catch (e) {
  console.log((e as Error).message);
}
async function* ag(a = t("ag", 5)) {
  yield a;
}
const it = ag();
console.log("async made");
(async () => {
  for await (const v of it) console.log(v);
})();
let base = 1;
function* late(x = base) {
  yield x;
}
const l = late();
base = 2;
console.log([...l]);
export {};
