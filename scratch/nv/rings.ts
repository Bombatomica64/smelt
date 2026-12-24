// An instance seen at an interface is that instance, though its type holds itself.
interface Link { id: number; next?: Link }
class Cell { next?: Cell; constructor(public id: number) {} get me(): Link { return this; } }

const a = new Cell(1);
a.next = a;
const view: Link = a;
console.log(view.id, view.next === view, view.next!.next!.next!.id);
view.id = 5;
console.log(a.id, a.next!.id);
a.id = 6;
console.log(view.id, view.next!.id, a.me.id, a.me === a.next);
view.next!.next!.id = 7;
console.log(a.id, view.id);

// A list, a map, a tuple and an optional of them.
const cells = [new Cell(10), new Cell(11), new Cell(12)];
cells.forEach((cell, at) => { cell.next = cells[(at + 1) % 3]; });
const views: Link[] = cells;
console.log(views.length, views[0].next === views[1], views[2].next === views[0], views[1].id);
views[1].id = 21;
console.log(cells[1].id, cells[0].next!.id);
const named: Map<string, Link> = new Map<string, Link>([["a", cells[0]], ["b", cells[2]]]);
named.get("b")!.next!.id = 30;
console.log(cells[0].id, named.get("a")!.id, named.get("a") === cells[0]);
const maybe: Link | undefined = cells.find((cell) => cell.id === 12);
maybe!.id = 13;
console.log(cells[2].id);

// The link is written through the view, and through the instance.
views[0].next = cells[2];
console.log(cells[0].next === cells[2], cells[0].next!.id);
cells[0].next = cells[1];
console.log(views[0].next === cells[1], views[0].next!.id);
views[0].next = undefined;
console.log(cells[0].next, "next" in cells[0], Object.keys(cells[0]).length);

function walk(from: Link, steps: number): number {
  let at: Link = from;
  let total = 0;
  for (let step = 0; step < steps; step++) { total += at.id; at = at.next ?? from; }
  return total;
}
console.log(walk(cells[1], 5), walk(a, 3));

// Two records that name each other.
interface Room { name: string; door?: Door }
interface Door { width: number; room?: Room }
class Hall { door?: Gate; constructor(public name: string) {} }
class Gate { room?: Hall; constructor(public width: number) {} }
const hall = new Hall("hall");
const gate = new Gate(2);
hall.door = gate; gate.room = hall;
const room: Room = hall;
room.door!.room!.name = "salon";
gate.width = 3;
console.log(hall.name, room.door!.width, room.door!.room === room);
const door: Door = gate;
console.log(door.room!.door === door, door.room === room);

// A class that extends it, and an interface seen as another.
class Mark extends Cell { label = "m"; }
const mark = new Mark(40);
mark.next = new Cell(41);
mark.next.next = mark;
const marked: Link = mark;
marked.next!.id = 42;
console.log(marked.next!.next === marked, mark.next.id, mark.label);
interface Named { id: number }
const narrow: Named = marked;
narrow.id = 43;
console.log(mark.id, marked.next!.next!.id);

// Records that hold a record of another type, with no ring.
interface Point { x: number }
interface Wide { x: number; y: number }
interface Holder { at: Point }
interface Full { at: Wide }
const full: Full = { at: { x: 1, y: 2 } };
const holder: Holder = full;
holder.at.x = 9;
full.at.y = 8;
console.log(full, holder.at === full.at, holder);
