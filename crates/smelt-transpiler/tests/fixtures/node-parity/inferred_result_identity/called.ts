// Where the answer of a call goes says what the callback it is given returns.
interface Box {
  value: string;
  n: number;
  more?: string;
}
const kept: Box[] = [];
function rows(): Box[] {
  return [3, 1, 2].map((n) => {
    const b = { value: "v" + n, n };
    kept.push(b);
    return b;
  });
}
const first = rows();
first[0]!.value = "changed";
console.log(
  kept[0]!.value,
  kept[0] === first[0],
  "more" in first[0]!,
  JSON.stringify(first),
);
function sorted(): Box[] {
  const all = [3, 1, 2].map((n) => ({ value: "s" + n, n }));
  all.sort((x, y) => x.n - y.n);
  all[0]!.n = 10;
  return all;
}
console.log(sorted(), Object.keys(sorted()[0]!).join());
function chained(): readonly Box[] {
  return [3, 1, 2]
    .map((n) => ({ value: "c" + n, n }))
    .filter((b) => b.n > 1)
    .sort((x, y) => x.n - y.n);
}
console.log(chained());
const row: Promise<Box> = Promise.resolve(1).then((n) => ({ value: "p", n }));
console.log(await row);
function other(): Box[] {
  return [1].map((n) => ({ n, value: "order" }));
}
console.log(JSON.stringify(other()), other());
interface Loose {
  value: string;
  n: unknown;
}
function loose(): Loose[] {
  return [1, 2].map((n) => ({ value: "l", n }));
}
const l = loose();
l[0]!.n = "text";
console.log(l, l[1]!.n === 2);
const both = [1].map((n) => ({ value: "b", n }));
const asBox: Box[] = both;
const asLoose: Loose[] = both;
asBox[0]!.value = "x";
console.log(asLoose[0]!.value, asBox[0] === both[0], both);
export {};
