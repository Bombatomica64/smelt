// A record of a generic type written in place and a dictionary of its
// properties are one object, wherever `T` comes from.
function put<T>(items: Record<string, T>, value: T): void {
  items.v = value;
  items.w = value;
}
function hold<T>(first: T, second: T): string {
  const box: { v: T } = { v: first };
  put(box, second);
  return JSON.stringify(box);
}
console.log(hold(1, 2), hold("a", "b"));

// Lists of the two, joined in one: every element is still the caller's object.
function join<T>(left: { v: T }[], right: Record<string, T>[]): Record<string, T>[] {
  return [...left, ...right];
}
function after<T>(left: Record<string, T>[], right: { v: T }[]): Record<string, T>[] {
  return left.concat(right);
}
const row = { v: 1 };
const dict: Record<string, number> = { w: 2 };
const all = join([row], [dict]);
all[0].v = 5;
all[1].w = 6;
console.log(row.v, dict.w);
const rows = [{ v: 1 }];
const dicts: Record<string, string>[] = [{ w: "x" }];
const tail = [{ v: "y" }];
const texts = after(dicts, tail);
texts[0]["w"] = "z";
texts.push({ z: "new" });
console.log(JSON.stringify(texts), dicts.length, dicts[0]["w"]);
const numbers = after([dict], rows);
numbers[1]["v"] = 7;
console.log(rows[0].v, JSON.stringify(numbers));

// The callee keeps the list it was given: what it adds reaches the caller.
function grow<T>(items: Record<string, T>[], next: T): void {
  items.push({ v: next });
  items[0].v = next;
}
const grown: { v: number }[] = [{ v: 1 }];
grow(grown, 9);
console.log(JSON.stringify(grown), grown[1].v);

