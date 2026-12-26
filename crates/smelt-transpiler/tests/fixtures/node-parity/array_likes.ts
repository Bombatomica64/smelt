// `Array.from` reads an iterable through its iterator and anything else by its
// `length`; `ArrayLike<T>` is a list whose elements a literal may write out.
export {};
function attempt(read: () => unknown): void {
  try { console.log(read()); } catch (error) { console.log(error instanceof TypeError ? "TypeError" : "other"); }
}

// Literals: written out, with gaps, with a length that is only known at run time.
console.log(Array.from({ length: 2, 0: 7, 1: 8 }), Array.from({ 0: "a", 1: "b", length: 2 }).join("-"));
console.log(Array.from({ length: 2, 0: 1, 1: "one" }), Array.from({ length: 3, 1: "x" }), Array.from({ length: 1, 0: "x", 1: "dropped" }));
const size = [1, 2, 3].length;
console.log(Array.from({ length: size, 0: "p", 2: "q" }), Array.from({ length: 2, 0: 3, 1: 4 }, (n, at) => n * 10 + at));
console.log(Array.from({ length: 2 }), Array.from({ length: 3 }, (_, at) => at * at), Array.from({ length: size }).length);
const order: string[] = [];
const note = (text: string): string => { order.push(text); return text; };
console.log(Array.from({ 1: note("second"), length: 2, 0: note("first") }), order);

// A slot of type `ArrayLike<T>`.
const typed: ArrayLike<number> = { length: 2, 0: 7, 1: 8 };
console.log(typed.length, typed[0], typed[1], Array.from(typed), Array.from(typed, (n) => n * 2));
function joined(parts: ArrayLike<string>): string {
  let text = "";
  for (let i = 0; i < parts.length; i++) text += parts[i];
  return `${text}/${parts.length}`;
}
console.log(joined({ length: 2, 0: "z", 1: "y" }), joined(["a"]), joined("bc"));
function count(items?: ArrayLike<number>): number { return items ? items.length : -1; }
console.log(count({ length: 1, 0: 5 }), count({ length: size, 0: 1, 1: 2, 2: 3 }), count());

// Values of a type that does not say.
const like: any = { length: 2, 0: 7, 1: 8 };
attempt(() => Array.from(like));
attempt(() => Array.from(like, (n: any, at: number) => n + at));
attempt(() => Array.from({ a: 1 } as any));
attempt(() => Array.from({ length: "2", 0: true } as any));
attempt(() => Array.from({ length: -1, 0: 1 } as any));
attempt(() => Array.from({ length: 1.9, 0: 1, 1: 2 } as any));
attempt(() => Array.from(5 as any));
attempt(() => Array.from(true as any));
attempt(() => Array.from(null as any));
attempt(() => Array.from(undefined as any));
attempt(() => Array.from([1, [2]] as any));
attempt(() => Array.from("hé" as any));
attempt(() => Array.from(new Set([1, 1, 2]) as any));
attempt(() => Array.from(new Map([["k", 1]]) as any));
attempt(() => Array.from(new Uint8Array([1, 2]) as any));
const source: any = [1, 2];
const copy = Array.from(source);
copy.push(3);
console.log(source, copy);

// A class instance and a union with an array-like arm.
class Shelf { length = 2; 0 = "left"; 1 = "right"; }
attempt(() => Array.from(new Shelf() as any));
function read(v: string | { length: number; 0: string }): string[] { return Array.from(v as ArrayLike<string>); }
attempt(() => read("ab"));
const from = Array.from;
attempt(() => [like, "xy"].map((v) => from(v)));

// Neither `for...of` nor spread takes one.
attempt(() => [...like]);
attempt(() => { for (const item of like) console.log(item); return "looped"; });

// A literal that writes every element is a list from the start.
function writtenOut(): number[] {
  const pair: ArrayLike<number> = { length: 2, 0: 7, 1: 8 };
  return Array.from({ length: 2, 0: pair[1], 1: pair[0] });
}
console.log(writtenOut());
