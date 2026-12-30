interface P { n: number }
function show(p: P | undefined): string { return p === undefined ? "absent" : "p" + p.n; }
function texts(xs: string[] | null): string { return xs === null ? "none" : xs.join("+"); }
function holds(): void {
  let p: P | undefined = { n: 1 };
  let xs: string[] | null = ["a"];
  p = { n: 2 };
  xs = ["b", "c"];
  const clear = (): void => { p = undefined; xs = null; };
  const again = (): string => { p = { n: 5 }; clear(); return show(p); };
  console.log(show(p), texts(xs));
  clear();
  console.log(show(p), texts(xs), p === undefined, `${xs}`);
  const box: { p?: P; list: (string[] | null)[] } = { p, list: [xs] };
  console.log(box.p === undefined, box.list.length, texts(box.list[0] ?? null));
  console.log(again());
  p = { n: 3 };
  clear();
}
holds();
function loop(): void {
  let last: string | undefined = "x";
  const drop = (at: number): void => { if (at % 2 === 1) last = undefined; };
  for (let i = 0; i < 4; i++) {
    last = "v" + i;
    drop(i);
    console.log(last);
    const seen: string | undefined = last;
    console.log(seen === undefined ? "gone" : seen.length);
  }
}
loop();
function returned(): number | undefined {
  let v: number | undefined;
  v = 4;
  [1].forEach(() => { v = undefined; });
  return v;
}
console.log(returned());
function tested(): void {
  let v: number | null = Math.max(1, 2);
  const clear = (): void => { v = null; };
  if (v !== null) { clear(); console.log(shown(v), v, String(v)); }
  const kept: number | null = v;
  console.log(shown(kept));
}
tested();
function shown(x: number | null): string { return x === null ? "null" : String(x); }
