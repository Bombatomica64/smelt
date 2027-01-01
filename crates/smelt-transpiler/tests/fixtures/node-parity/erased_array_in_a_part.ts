// An array in an erased part of a value stays that array where the value goes to a slot
// of another type, which reads the part as a list.
interface Loose { xs: unknown }
interface Open { xs: any }
interface Tight { xs: number[] }

function parsed(text: string): unknown { return JSON.parse(text); }

{
  const loose: Loose = { xs: parsed("[1,2]") };
  const tight = loose as Tight;
  tight.xs.push(9);
  console.log("cast", JSON.stringify(loose.xs), tight.xs === loose.xs, tight.xs.length);
}
{
  const open: Open = { xs: parsed("[1,2]") };
  const tight: Tight = open;
  tight.xs.push(9);
  open.xs.push(10);
  console.log("moved", JSON.stringify(open.xs), tight.xs === open.xs, tight.xs.length);
}
{
  const grow = (tight: Tight): number => tight.xs.push(9);
  const open: Open = { xs: parsed("[1,2]") };
  console.log("argument", grow(open), JSON.stringify(open));
}
{
  const raw = parsed("[1]");
  const held = new Map<string, unknown>([["a", raw]]);
  const typed = held as Map<string, number[]>;
  typed.get("a")!.push(9);
  console.log("map", JSON.stringify(raw), typed.get("a")!.length);
}
{
  const raw = parsed("[1]");
  const pair: [string, unknown] = ["a", raw];
  const typed = pair as [string, number[]];
  typed[1].push(9);
  console.log("tuple", JSON.stringify(raw), JSON.stringify(pair), typed[1].length);
}
{
  interface First { kind: "first"; xs: unknown }
  interface Other { kind: "other"; n: number }
  interface Typed { kind: "first"; xs: number[] }
  const raw = parsed("[1]");
  const make = (first: boolean): First | Other => (first ? { kind: "first", xs: raw } : { kind: "other", n: 1 });
  const typed = make(true) as Typed;
  typed.xs.push(9);
  console.log("union", JSON.stringify(raw), typed.xs.length);
}

function add(xs: number[]): void { xs.push(9); }
{
  const raw = parsed("[1]");
  const cast = add as (xs: any) => void;
  const moved: (xs: any) => void = add;
  cast(raw);
  moved(raw);
  console.log("parameter", JSON.stringify(raw));
}
{
  const raw = parsed("[1]");
  function get(): unknown { return raw; }
  const typed = get as () => number[];
  typed().push(9);
  console.log("result", JSON.stringify(raw), typed().length);
}
{
  // A function that takes a function: its own parameter's parameter crosses back.
  const kept: number[][] = [];
  const each = (visit: (xs: number[]) => void): void => { const own = [1]; kept.push(own); visit(own); own.push(3); };
  const loose = each as (visit: (xs: any) => void) => void;
  let seen: any;
  loose((xs) => { xs.push(2); seen = xs; });
  console.log("callback", JSON.stringify(kept), JSON.stringify(seen), seen.length);
}
