// A generic function hands its `T` on to another that asks which absent value
// it is: as it is, wrapped in a list, a record, a map or another absence, and
// through a chain of them.
function typed<T>(value: T): string {
  return typeof value;
}

function json<T>(value: T): string | undefined {
  return JSON.stringify(value);
}

function log<T>(value: T): void {
  console.log(value);
}

function once<T>(value: T): string {
  return typed(value);
}

function twice<T>(value: T): string {
  return once(value) + once(value);
}

function listed<T>(value: T): string | undefined {
  return json([value, value]);
}

function nested<T>(value: T): string | undefined {
  return json([[value]]);
}

function held<T>(value: T): string | undefined {
  return json({ inner: value, all: [value] });
}

function maybe<T>(value: T, there: boolean): string {
  const read: T | undefined = there ? value : undefined;
  return typed(read);
}

function orNull<T>(value: T, there: boolean): string {
  const read: T | null = there ? value : null;
  return typed(read);
}

function shown<T>(value: T): void {
  log(value);
  log([value]);
  log(new Map([["k", value]]));
}

function later<T>(value: T): () => string {
  return () => typed(value);
}

function swap<A, B>(first: A, second: B): string {
  return pair(second, first);
}

function pair<A, B>(first: A, second: B): string {
  return typed(first) + "," + typed(second);
}

function count<T>(value: T, times: number): string {
  return times === 0 ? typed(value) : count(value, times - 1);
}

class Reader {
  read<T>(value: T): string {
    return typed(value);
  }

  again<T>(value: T): string {
    return this.read(value) + viaStatic(value);
  }
}

class Lists {
  static all<T>(values: T[]): string {
    return String(json(values));
  }
}

function viaStatic<T>(value: T): string {
  return Lists.all([value]);
}

function run(n: number | null, u: number | undefined, list: (number | null)[]): void {
  console.log(once(n), once(u), twice(n), twice(u), later(n)(), later(u)());
  console.log(listed(n), listed(u), nested(n), nested(u), listed(list));
  console.log(held(n), held(u), held(list));
  console.log(maybe(n, true), maybe(n, false), maybe(u, true), orNull(n, false), orNull(u, true), orNull(u, false));
  shown(n);
  shown(u);
  console.log(swap(n, u), swap(u, n), count(n, 2), count(u, 2));
  console.log(new Reader().again(n), new Reader().again(u));
}

run(null, undefined, [null, 1]);
run(1, 2, []);
