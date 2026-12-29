function loose(a, b) { return a + b; }
function pattern({ x, y }, [first, second]) { return x + y + first + second; }
function rest(head, ...tail) { return head + tail.length + tail.join("-"); }
const arrow = (value) => value * 2;
const expression = function (value) { return value.name; };
class Box {
  held;
  static made;
  constructor(held) { this.held = held; Box.made = held; }
  add(more) { return this.held + more; }
  set size(next) { this.held = next; }
  get size() { return this.held; }
}
interface Named { name; greet(other): string; }
type Callback = (value, index: number) => void;
const named: Named = { name: "n", greet(other) { return "hi " + other; } };
const seen: string[] = [];
const each: Callback = (value, index) => { seen.push(String(value) + index); };
function optional(a?, b = 2) { return (a === undefined ? "none" : a) + b; }
let later;
later = 5;

abstract class Base { abstract go(step); run() { return this.go(3); } }
class Runner extends Base { go(step) { return step + 1; } }
console.log(loose(1, 2), loose("a", "b"), pattern({ x: 1, y: 2 }, [3, 4]), rest("h", 1, 2));
console.log(arrow(4), expression({ name: "e" }));
const box = new Box(7);
console.log(box.add(1), box.size, Box.made); box.size = "s"; console.log(box.add("t"));
each("v", 1); each(3, 2);
console.log(named.name, named.greet("o"), seen, optional(), optional("p", 3), later + 1, new Runner().run());
const table = { x: 1 }; let key: string = "x"; console.log(table[key], table[key + "y"]);
const holder = { n: 4, read: function () { return this.n; } };
console.log(holder.read());
function counted() { return this.count; }
console.log(counted.call({ count: 9 }));
export {};
