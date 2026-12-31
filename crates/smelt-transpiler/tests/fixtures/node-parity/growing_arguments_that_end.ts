export {};
// `string[]` does not mention `T`, so there are two types and no more.
interface Ends<T> { value: T; next?: Ends<string[]> }
const ends: Ends<number> = { value: 1, next: { value: ["a"], next: { value: ["b", "c"] } } };
console.log(ends.value + 1, ends.next?.value.join(), ends.next?.next?.value.length);
interface Outer<T> { value: T; held?: Held<T[]> }
interface Held<U> { item: U }
const outer: Outer<number> = { value: 1, held: { item: [2, 3] } };
console.log(outer.value + 1, outer.held?.item.map((n) => n + 1));
