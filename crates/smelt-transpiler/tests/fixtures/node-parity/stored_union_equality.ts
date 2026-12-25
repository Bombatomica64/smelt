// `===` on the union field of a generic record, which is stored in the enum of
// `Slot<T>`: `T` is the arm that comes first in the source and not in the enum.
interface Slot<T> { held: T | string; spare?: T | string }
type Held = Slot<number>["held"];
function same(a: Held | undefined, b: Held | undefined): boolean { return a === b; }
function slot(held: number | string, spare?: number | string): Slot<number> { return { held, spare }; }
const one = slot(1, "1"), text = slot("1", 1), bare = slot(NaN);
console.log(same(one.held, text.spare), same(one.spare, text.held), same(one.held, one.spare));
console.log(same(text.held, text.spare), same(bare.held, bare.held), same(bare.spare, undefined));
console.log(same(one.held, undefined), same(undefined, one.spare), one.spare === text.held, one.held === text.held);
console.log([one.spare, bare.spare].includes(text.held), [one.held].indexOf(text.held));
export {};
