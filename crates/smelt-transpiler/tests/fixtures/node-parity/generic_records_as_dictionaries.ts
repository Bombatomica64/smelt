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


// A record in a list or a tuple is the same object when the container holds
// dictionaries, and the two lists are one array.
function rewrite<T>(items: Record<string, T>[], next: T): void {
  items[0].v = next;
  items.push({ v: next });
}
function rewritten<T>(first: T, next: T): string {
  const own: { v: T } = { v: first };
  const held: { v: T }[] = [own];
  rewrite(held, next);
  return `${own.v} ${held.length}`;
}
function paired<T>(first: T, next: T): T {
  const own: { v: T } = { v: first };
  const pair: [Record<string, T>, number] = [own, 1];
  pair[0].v = next;
  return own.v;
}
console.log(rewritten(1, 2), rewritten("a", "b"), paired(1, 2), paired("a", "b"));

// The dictionary alone says what `T` is.
function last<T>(items: { v: T }[]): T {
  return items[items.length - 1].v;
}
const maybe: Record<string, number | null>[] = [{ v: null }, { v: 3 }];
const seen = last(maybe as { v: number | null }[]);
console.log(last(rows) + 1, seen);
