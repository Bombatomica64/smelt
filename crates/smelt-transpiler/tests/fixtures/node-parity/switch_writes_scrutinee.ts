// A `switch` over a value that its own arms write.
type Box = { text: string };
function same(a: Box, b: Box): void { console.log(a === b); }
function plain(box: Box): void {
  switch (box.text) {
    case "a":
      box.text = "b";
      break;
    default:
      box.text += "!";
  }
}
function units(box: Box): void {
  switch (box.text) {
    case "\ud83d":
      box.text = "\ufffd";
      break;
    case "\ufffd":
      box.text = "done";
      break;
    default:
      box.text += "!";
  }
}
const one: Box = { text: "a" };
const two = one;
same(one, two);
plain(one); plain(two); console.log(two.text);
one.text = "\ud83d";
units(one); units(two); units(one); console.log(two.text);
let held = "\ud83d";
const step = (): void => {
  switch (held) {
    case "\ud83d": held = "x"; break;
    default: held += "y";
  }
};
step(); step(); console.log(held);
class Machine {
  state: string | undefined = "idle";
  turns = 0;
  next(): void {
    switch (this.state) {
      case "idle": this.state = "busy"; break;
      case "busy": this.state = undefined; break;
      default: this.reset();
    }
  }
  reset(): void { this.state = "idle"; this.turns += 1; }
  count(): void {
    switch (this.turns) {
      case 0: this.turns = 5; break;
      case 5: this.turns = 7; break;
      default: this.turns = 0;
    }
  }
}
const machine = new Machine();
for (let turn = 0; turn < 4; turn += 1) {
  machine.next();
  machine.count();
  switch (machine.state) {
    case "busy":
      if (turn === 0) { machine.state = "idle"; continue; }
      break;
    case undefined: break;
    default: machine.state += "?";
  }
  console.log(machine.state, machine.turns);
}
console.log(machine.state, machine.turns);

// An item, an entry and a number, held by a second name, and a captured list.
type Rows = string[];
function sameRows(a: Rows, b: Rows): void { console.log(a === b); }
function items(rows: Rows): void {
  switch (rows[0]) {
    case "a":
      rows[0] = "b";
      rows.push("pushed");
      break;
    case "b":
      rows.length = 0;
      break;
    default:
      rows.push("c");
  }
}
type Names = Record<string, string>;
function sameNames(a: Names, b: Names): void { console.log(a === b); }
function entries(names: Names, key: string): void {
  switch (names[key]) {
    case "a":
      names[key] = "b";
      names.more = "added";
      break;
    case "b":
      delete names[key];
      break;
    default:
      names[key] = "c";
  }
}
function numbers(marks: number[]): void {
  switch (marks[0]) {
    case 1: marks[0] = 2; marks.push(9); break;
    case 2: marks.pop(); marks[0] = 3; break;
    default: marks.push(0);
  }
}
const rows: Rows = ["a"];
const sameRow = rows;
sameRows(rows, sameRow);
items(rows); items(sameRow); console.log(sameRow.length); items(rows); console.log(sameRow.join());
const names: Names = { k: "a" };
const alias = names;
sameNames(names, alias);
entries(names, "k"); console.log(JSON.stringify(alias)); entries(alias, "k"); entries(names, "k"); console.log(JSON.stringify(alias));
const marks = [1];
const seen = marks;
console.log(marks === seen);
numbers(marks); numbers(seen); numbers(marks); console.log(seen.join());
const shelves: { rows: Rows; names: Names }[] = [{ rows: ["a"], names: { k: "a" } }];
const shelf = shelves[0]!;
switch (shelves[0]!.rows[0]) {
  case "a": shelf.rows[0] = "z"; shelf.rows.push("y"); break;
  default: break;
}
switch (shelf.names["k"]) {
  case "a": shelves[0]!.names["k"] = "z"; break;
  default: break;
}
console.log(shelves[0]!.rows.join(), JSON.stringify(shelf.names));
const table = new Map<string, string>([["k", "a"]]);
const tableToo = table;
switch (table.get("k")) {
  case "a": tableToo.set("k", "b"); tableToo.set("j", "c"); break;
  default: break;
}
console.log([...table.entries()].join(";"));
let captured = ["a"];
const turn = (): void => {
  switch (captured[0]) {
    case "a": captured[0] = "b"; captured = ["d", ...captured]; break;
    default: captured.push("e");
  }
};
turn(); turn(); console.log(captured.join());
