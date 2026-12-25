// A change of what a getter answered runs no setter, through a view and directly.
class Box {
  constructor(public n: number) {}
}
class Shelf {
  private held: number[] = [3, 1, 2];
  private one: Box = new Box(1);
  protected both: [number, number] = [1, 2];
  sets = 0;
  get items(): number[] { return this.held; }
  set items(next: number[]) { this.sets += 1; this.held = [...next]; }
  get box(): Box { return this.one; }
  set box(next: Box) { this.sets += 1; this.one = new Box(next.n); }
  get pair(): [number, number] { return this.both; }
  set pair(next: [number, number]) { this.sets += 1; this.both = [next[0], next[1]]; }
}
class Other extends Shelf {
  private own: [number, number] = [5, 6];
  get pair(): [number, number] { return this.own; }
  set pair(next: [number, number]) { this.sets += 10; this.own = next; }
}
class Fresh {
  items: number[] = [];
  box = new Box(0);
  sets = 0;
  get pair(): [number, number] { return [3, 4]; }
  set pair(_next: [number, number]) { this.sets += 1; }
}
interface Held { items: number[]; box: Box; pair: [number, number]; readonly sets: number; }

function change(view: Held): void {
  const { items, box, pair } = view;
  view.items.push(1);
  view.items[0] = 9;
  view.items.sort();
  view.box.n = 2;
  view.box.n += 1;
  view.pair[0] = 7;
  view.pair[1] += 1;
  console.log(view.items.join(), view.box.n, view.pair[0], view.pair[1], view.sets);
  console.log(items === view.items, box === view.box, pair === view.pair);
  view.items = [4];
  view.pair = [0, 0];
  console.log(view.items.join(), view.pair[0], view.sets);
}
for (const shelf of [new Shelf(), new Other(), new Fresh()]) change(shelf);

const direct = new Shelf();
direct.items.push(1);
direct.items[0] = 9;
direct.box.n = 2;
direct.pair[0] = 7;
direct.pair[1]++;
console.log(direct.items.join(), direct.box.n, direct.pair[0], direct.pair[1], direct.sets);
