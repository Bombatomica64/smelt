// A callback parameter with a fallback of another signature, or chosen between two.
export {};
type Pick = (item: string) => boolean;
const all = (): boolean => true;
function count(items: string[], pick: Pick): number {
  return items.filter(pick ?? (() => true)).length;
}
function chosen(items: string[], strict: boolean, pick: Pick): string[] {
  const used = strict ? pick : all;
  return items.filter(used);
}
function kept(pick?: Pick): Pick {
  return pick ?? all;
}
function either(first: boolean, short: () => number, long: (a: number, b: string) => number): number {
  const run = first ? short : long;
  return run(2, "xyz");
}
const isB: Pick = (x) => x === "b";
console.log(count(["a", "b"], isB), count(["a", "b"], all));
console.log(chosen(["a", "b"], true, isB), chosen(["a", "b"], false, isB));
console.log(kept()("z"), kept(isB)("z"), kept(isB) === isB, kept() === all);
console.log(either(true, () => 7, (a, b) => a + b.length), either(false, () => 7, (a, b) => a + b.length));
const picks: Pick[] = [isB, isB ?? all, false ? isB : all];
console.log(picks.map((pick) => pick("b")), picks[2] === all);
