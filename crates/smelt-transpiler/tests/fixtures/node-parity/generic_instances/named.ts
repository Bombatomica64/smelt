// A: only the result names the parameter.
interface Parcel { id: number; weight: number }
interface Ticket { code: string; seat: number }
type Box = Parcel;
type Step<V> = { done: boolean; next: V[] };
const halt = <V>(): Step<V> => ({ done: true, next: [] });
function limited<V>(n: number): (value: V) => Step<V> {
  let left = n;
  return (value) => { left -= 1; return { done: left <= 0, next: [value] }; };
}
const parcels = limited<Parcel>(2);
const boxes = limited<Box>(1);
const tickets = limited<Ticket>(1);
console.log(parcels({ id: 1, weight: 4 }).next[0].weight, parcels({ id: 2, weight: 5 }).done);
console.log(boxes({ id: 3, weight: 6 }).next[0].id, tickets({ code: "a", seat: 9 }).next[0].seat);
const none: Step<Ticket> = halt();
console.log(none.next.length, halt<Parcel>().done);
