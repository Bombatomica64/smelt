// The negative side of `generic_method_unrelated_erasure`: here the erased
// value DOES flow into a slot typed by the type parameter, or the return type
// spells the parameter where Rust reads it. Each must still print what Node
// prints, whichever way the definition is emitted.

interface Todo {
  id: number;
  title: string;
}

/** An erased value recovered as the caller's `T`. */
function firstOr<T>(items: T[], raw: string): T {
  const parsed = JSON.parse(raw) as any;
  return parsed ?? items[0];
}

/** A return type that structures `T`, filled from an erased value. */
type Wrapped<T> = { value: T; note: string };
function wrap<T>(value: T, raw: string): Wrapped<T> {
  const erased = { value: JSON.parse(raw), note: typeof value } as any;
  return erased;
}

/** A `T | null` return filled from an erased value: `null` must stay `null`. */
function orNull<T>(value: T, raw: string): T | null {
  const erased = JSON.parse(raw) as any;
  return erased === 0 ? value : erased;
}

/** A method whose class parameter IS spelled by its signature, on an `any` receiver. */
class Store<V = any> {
  entries: string[] = [];
  put<K extends string>(key: K, value: V): string {
    const line = `${key}=${JSON.stringify(value)}`;
    this.entries.push(line);
    return line;
  }
}

const todos: Todo[] = [{ id: 1, title: "a" }];
const recovered = firstOr(todos, '{"id":7,"title":"from json"}');
console.log(recovered.id, recovered.title, firstOr(todos, "null").title);
const head: Todo = todos[0];
const wrapped = wrap(head, '{"id":8,"title":"w"}');
console.log(wrapped.note, JSON.stringify(wrapped.value));
const kept: number | null = orNull(5, "0");
const parsed: number | null = orNull(5, "7");
const empty: number | null = orNull(5, "null");
console.log(kept, parsed, empty === null, empty === undefined);
const store: Store = new Store();
console.log(store.put("k", { nested: [1, true] }), store.put("n", 3), store.entries.length);
