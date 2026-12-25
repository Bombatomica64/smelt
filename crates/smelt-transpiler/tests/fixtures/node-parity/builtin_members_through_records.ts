interface HasLength {
  length: number;
}
interface Shouts {
  toUpperCase(): string;
}
interface Fixed {
  toFixed(digits: number): string;
}
interface Loose {
  length?: number;
  missing?: string;
}

function attempt(read: () => unknown): string {
  try {
    return String(read());
  } catch (error) {
    return "threw " + (error as Error).name;
  }
}

const text: unknown = "hello";
const list: unknown = [1, 2, 3];
const amount: unknown = 3.14159;
const nothing: unknown = null;
const absent: unknown = undefined;
const callback: unknown = (a: number, b: number) => a + b;

// An erased value through a named, an inline and an optional type.
console.log((text as HasLength).length, (list as HasLength).length, (callback as HasLength).length);
console.log((text as { length: number }).length, (list as { length: number }).length);
const held = text as HasLength;
console.log(held.length);
const inline = text as { length: number };
console.log(inline.length);
const { length } = text as HasLength;
console.log(length);
const loose = text as Loose;
console.log(loose.length, loose.missing);
console.log((amount as Loose).length === undefined, (true as unknown as Loose).missing === undefined);

// Methods come from the prototype, bound to the value.
console.log((text as Shouts).toUpperCase(), (amount as Fixed).toFixed(2));
const shouts = text as Shouts;
console.log(shouts.toUpperCase());

// Typed values at a parameter, a binding, an optional and a generic bound.
function named(value: HasLength): number {
  return value.length;
}
function unnamed(value: { length: number }): number {
  return value.length;
}
function maybe(value?: HasLength): number {
  return value ? value.length : -1;
}
function maybeUnnamed(value?: { length: number } | null): number {
  return value ? value.length : -1;
}
function bound<T extends { length: number }>(value: T): number {
  return value.length;
}
function shout(value: Shouts): string {
  return value.toUpperCase();
}
function fixed(value: Fixed): string {
  return value.toFixed(1);
}
const word: string = "héllo😀";
const numbers: number[] = [1, 2];
console.log(named("abc"), named(word), named(numbers), named({ length: 9 }), named(text as HasLength));
console.log(unnamed("abc"), unnamed(word), unnamed(numbers), unnamed({ length: 9 }), unnamed(text as string));
console.log(maybe("abc"), maybe(numbers), maybe(), maybeUnnamed("abcd"), maybeUnnamed(numbers), maybeUnnamed(null));
console.log(bound("abcd"), bound([1]), bound({ length: 9 }), bound(text as HasLength));
console.log(named([1, 2, 3]), unnamed(["a"]), maybe([4, 5]), maybeUnnamed([[1], [2]]), named([]));
console.log(shout("abc"), fixed(2.25));
const typed: { length: number } = "abc";
console.log(typed.length, ("abcde" as { length: number }).length);

// Every element of a list is read the same way.
const many = [text, list] as HasLength[];
console.log(many.map((item) => item.length).join(","));
const texts = ["a", "bb"] as { length: number }[];
console.log(texts.map((item) => item.length).join(","));
const speakers = [text] as Shouts[];
console.log(speakers.map((item) => item.toUpperCase()).join(","));

// `null` and `undefined` have no members.
console.log(attempt(() => (nothing as HasLength).length), attempt(() => (absent as HasLength).length));

// An object is still the object itself.
const box = { length: 1 };
const view = box as HasLength;
box.length = 5;
console.log(view.length, Object.keys(view).join(","));
