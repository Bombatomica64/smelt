export {};
{ interface Item { n: number; xs: number[] } const a: Item = { n: 1, xs: [1] }; console.log(a); }
{
  interface Item { n: number; s: string }
  interface Sub extends Item { t: string }
  const b: Sub = { n: 1, s: "s", t: "t" };
  const f = (x: Sub): string => x.s + x.t;
  console.log(b, f(b));
}
