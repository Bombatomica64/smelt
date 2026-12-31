export {};
function once(): string {
  const read = (x: Only): string => x.a + x.inner.b.join();
  interface Only { a: string; inner: Deep }
  type Deep = { b: number[] };
  const deep: Deep = { b: [1, 2] };
  const only: Only = { a: "a", inner: deep };
  const again = (x: Only, y: Deep): string => read(x) + y.b.length;
  deep.b.push(3);
  return read(only) + again(only, deep);
}
{
  const area = (s: Sides): number => s.w * s.h;
  type Sides = { w: number; h: number };
  const sides: Sides = { w: 2, h: 3 };
  console.log(area(sides));
  { const area = (s: Sides): string => s.t; interface Sides { t: string } const x: Sides = { t: "t" }; console.log(area(x)); }
  const more: Sides[] = [sides, { w: 1, h: 1 }];
  console.log(more.map(area));
}
{ type Sides = { n: number }; const s: Sides = { n: 1 }; console.log(s); }
console.log(once(), once());
