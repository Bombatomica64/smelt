// One `Cell<number | null>` spelled in two modules is one type.
import { Cell, open, plain, same, shared } from "./cell.ts";
interface Reader<T> { value: T; isNull(): boolean }
interface Slot { cell: Cell<number | null>; name: string }
function read<T>(r: Reader<T>): string { return `${r.value} ${r.isNull()}`; }
function first<T>(cells: Cell<T>[]): Cell<T> { return cells[0]; }
const mine = new Cell<number | null>(null);
let held: Cell<number | null> = open();
console.log(held.isNull(), held.isMissing(), held.or(3));
held = mine;
console.log(held === mine, same(held, mine), same(held, open()));
shared.push(mine);
console.log(shared.map((c) => c.isNull()).join(), shared.indexOf(mine), first(shared).isNull(), first(shared) === shared[0]);
const slot: Slot = { cell: shared[1], name: "s" };
slot.cell.set(null);
console.log(shared[1].isNull(), slot.cell === shared[1]);
slot.cell = mine; mine.set(8);
console.log(slot.cell.value, slot.cell.or(1), read(mine), read(plain(5)), plain(6).or(7));
const gone = new Cell<number | undefined>(undefined);
console.log(gone.isNull(), gone.isMissing(), gone.or(2));
const both: Cell<number | null | undefined>[] = [new Cell<number | null | undefined>(null), new Cell<number | null | undefined>(undefined)];
for (const c of both) console.log(c.isNull(), c.isMissing(), c.or(9));
