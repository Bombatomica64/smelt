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
