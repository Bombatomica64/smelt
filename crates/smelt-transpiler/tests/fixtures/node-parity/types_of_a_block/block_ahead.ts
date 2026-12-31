export {};
{ interface Item { n: number } const a: Item = { n: 1 }; console.log(a); }
{
  interface Sub extends Item { t: string }
  interface Holds { i: Item; l: Kind }
  const f = (x: Sub): string => x.s + x.t; const g = (x: Holds): string => x.i.s + x.l;
  interface Item { s: string }
  type Kind = "k";
  console.log(f({ s: "s", t: "t" }), g({ i: { s: "i" }, l: "k" }));
}
