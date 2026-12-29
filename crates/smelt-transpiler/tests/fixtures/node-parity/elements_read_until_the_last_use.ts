// An element read into a name and written over later: the name keeps the
// element it was read as, and the list takes the write.

type Item = { id: number; name: string; tags: string[] };

function make(id: number): Item {
  return { id, name: "n" + id, tags: ["t" + id] };
}

// Written after the last use, in a straight line and in a loop.
function straight(items: Item[]): string {
  const item = items[0]!;
  const text = item.name + item.id;
  items.push(make(9));
  items[0] = make(8);
  return text + items.length + items[0]!.name;
}
function looped(items: Item[]): number {
  let total = 0;
  for (let i = 0; i < 3; i++) {
    const item = items[i]!;
    total += item.id + item.tags.length;
    items.push(make(total));
  }
  return total + items.length;
}

// Written before the last use: the name keeps the first element.
function before(items: Item[]): string {
  const item = items[0]!;
  items[0] = make(7);
  return item.name + items[0]!.name;
}
function acrossRounds(items: Item[]): string {
  const first = items[0]!;
  let text = "";
  for (let i = 0; i < 2; i++) {
    text += first.name;
    items[0] = make(20 + i);
  }
  return text + items[0]!.name;
}

// One way writes, the other uses.
function branches(items: Item[], write: boolean): string {
  const item = items[1]!;
  let text = "-";
  if (write) {
    items[1] = make(30);
    text = "written";
  } else {
    text = item.name;
  }
  return text + items[1]!.name;
}
function bothUse(items: Item[], write: boolean): string {
  const item = items[1]!;
  if (write) {
    items[1] = make(31);
  }
  return item.name + items[1]!.name;
}
function leavesEarly(items: Item[]): string {
  for (let i = 0; i < items.length; i++) {
    const item = items[i]!;
    if (item.id === 2) {
      break;
    }
    if (item.id > 100) continue;
    console.log("passed", item.name);
  }
  items.push(make(40));
  return "" + items.length;
}
function switched(items: Item[]): string {
  const item = items[0]!;
  switch (item.id) {
    case 1:
      items.pop();
      return "one";
    case 2:
      return item.name;
    default:
      items.push(make(41));
      return "other" + items.length;
  }
}

// Written by code that is called.
function called(items: Item[], write: (list: Item[]) => void): string {
  const item = items[0]!;
  const text = item.name;
  write(items);
  return text + items[0]!.name;
}
function calledBetween(items: Item[], write: () => void): string {
  const item = items[0]!;
  write();
  return item.name;
}
function lentToIt(items: Item[], write: (item: Item) => void): string {
  const item = items[0]!;
  write(item);
  return items[0]!.name;
}

// Thrown out of.
function thrown(items: Item[], fail: (id: number) => number): string {
  const item = items[0]!;
  let text = "";
  try {
    text += fail(item.id);
    items.push(make(50));
  } catch {
    items.push(make(51));
    text += "caught" + items.length;
  }
  items[0] = make(52);
  return text + items[0]!.name;
}
function usedByTheHandler(items: Item[], fail: (id: number) => number): string {
  const item = items[0]!;
  try {
    items[0] = make(60);
    fail(1);
    return "none";
  } catch {
    return item.name + items[0]!.name;
  }
}

// The name of the list is given another list.
function rebound(items: Item[]): string {
  const item = items[0]!;
  const text = item.name;
  items = [make(70)];
  return text + items[0]!.name;
}
function reboundBefore(items: Item[]): string {
  const item = items[0]!;
  items = [make(71)];
  return item.name + items[0]!.name;
}

// Never used, and a field of it named by what follows.
function unused(items: Item[]): number {
  const item = items[0];
  items.push(make(80));
  return items.length;
}
interface Boxed { item: Item; extra: number }
function named(all: Boxed[]): string {
  const boxed = all[0]!;
  const tags = boxed.item.tags;
  all.pop();
  return tags.join() + all.length;
}
function pair(items: Item[]): string {
  const left = items[0]!;
  const right = items[1]!;
  const less = left.id < right.id;
  if (less) {
    items[0] = right;
    items[1] = left;
  }
  return items.map((item) => item.name).join();
}

const three = () => [make(1), make(2), make(3)];
console.log(straight(three()), looped(three()));
console.log(before(three()), acrossRounds(three()));
console.log(branches(three(), true), branches(three(), false));
console.log(bothUse(three(), true), bothUse(three(), false));
console.log(leavesEarly(three()), switched(three()), switched([make(2)]), switched([make(5)]));
console.log(called(three(), (list) => { list[0] = make(42); list.push(make(43)); }));
const outer = three();
console.log(calledBetween(outer, () => { outer[0] = make(44); outer.push(make(45)); }), outer.length);
console.log(lentToIt(outer, (item) => { outer.push(item); outer[0] = make(46); }), outer.length);
const boom = (id: number): number => { throw new Error("boom" + id); };
console.log(thrown(three(), boom), thrown(three(), (id) => id));
console.log(usedByTheHandler(three(), boom));
console.log(rebound(three()), reboundBefore(three()));
console.log(unused(three()), named([{ item: make(4), extra: 1 }]), pair(three()));

// A field of the element written through the name: the list has the same object.
class Counter { count = 0; constructor(public name: string) {} }
function counted(counters: Counter[]): number {
  let total = 0;
  for (const counter of counters) {
    counter.count += 2;
    counter.name = counter.name + "!";
    total += counter.count;
  }
  return total;
}
function countedThenAdded(counters: Counter[]): string {
  const counter = counters[0]!;
  counter.count = 7;
  counters.push(counter);
  counters[0] = new Counter("new");
  return counters.map((each) => each.name + each.count).join();
}
const counters = [new Counter("a"), new Counter("b")];
console.log(counted(counters), counters.map((each) => each.name + each.count).join());
console.log(countedThenAdded(counters));
