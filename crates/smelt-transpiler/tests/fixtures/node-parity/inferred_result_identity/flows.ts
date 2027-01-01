// A result handed on at a declared type.
interface Box {
  value: string;
}
interface Two {
  p: number;
  q: string;
}
const mk = (v: string) => ({ value: v });
const b: Box = mk("a");
b.value = "n";
console.log(b);
const takes = (f: () => Box) => {
  const x = f();
  x.value += "!";
  return x;
};
const held = mk("h");
console.log(takes(() => held) === held, held.value);
function two(n: number) {
  return { p: n, q: "q" + n };
}
const list: Two[] = [two(1), two(2)];
const map = new Map<string, Two>();
const t = two(3);
map.set("t", t);
map.get("t")!.p = 30;
list.push(t);
console.log(t.p, list[2] === t, JSON.stringify(list));
class K {
  kept: Two | undefined;
  keep(x: Two): Two {
    this.kept = x;
    return x;
  }
}
const k = new K();
const o = two(4);
console.log(k.keep(o) === o);
k.kept!.q = "w";
console.log(o.q, k.kept === o);
function outer() {
  const r = [1, 2].map((n) => {
    const s = two(n);
    return { s, n };
  });
  r[0]!.s.p = 8;
  return r;
}
console.log(JSON.stringify(outer()), outer()[0]!.s.q);
export {};
