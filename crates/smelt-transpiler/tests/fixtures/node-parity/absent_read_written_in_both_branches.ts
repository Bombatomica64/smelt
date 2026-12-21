let x: number;
const flag: boolean = Date.now() < 0;
if (flag) { x = 1; } else { x = 2; }
function get(): number { return x; }
console.log(get());
let mode: string;
const n: number = Date.now() > 0 ? 2 : 1;
switch (n) {
  case 1: mode = "one"; break;
  case 2: mode = "two"; break;
  default: mode = "many";
}
function readMode(): string { return mode; }
console.log(readMode());
