// A generic function that may answer `null`, given the union field of a generic
// record: `T` is the union `Dog | string`, which is stored in the enum of `Slot<T>`.
interface Slot<T> { held: T | string; spare?: T | string }
class Dog { constructor(public age: number) {} }
function when<T>(value: T, keep: boolean): T | null { return keep ? value : null; }
function given<T>(value: T | null, other: T): T { return value === null ? other : value; }
function dogs(): Slot<Dog> { return { held: new Dog(1) }; }
function numbers(): Slot<number> { return { held: 1, spare: "s" }; }
const kennel = dogs();
const got = when(kennel.held, true);
if (got !== null && typeof got !== "string") { got.age = 5; }
console.log(JSON.stringify(kennel), got === kennel.held, when(kennel.held, false));
const again = when(kennel.held, true);
if (again !== null && typeof again !== "string") { again.age += 1; }
console.log(JSON.stringify(kennel), given(when(kennel.held, false), "none"));
const slot = numbers();
console.log(when(slot.held, true), when(slot.held, false), given(null, slot.held), when(slot.spare, true));
export {};
