class Bag {
  [key: string]: string;
}
class Derived extends Bag {
  size: string = "0";
}
export function readDynamic(derived: Derived): string {
  return derived.dynamic;
}
const d = new Derived(); console.log(readDynamic(d)); d.dynamic = "set"; console.log(readDynamic(d), d.size);
interface N { [k: string]: number; size: number } const n: N = { size: 1 }; const r = n.gone; console.log(r, n["gone"], typeof n.gone);
const p: Record<string, string> = {}; console.log(p.gone, p["gone"]);
