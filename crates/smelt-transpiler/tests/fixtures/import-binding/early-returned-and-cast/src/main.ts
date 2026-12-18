// A function returned from another, or reached through a cast, may run from
// there on: its read of a later binding throws before the binding is
// initialized, and reads the value after, as in Node.
function read(): number {
  console.log("read");
  return late;
}
function pick(): () => number {
  console.log("pick");
  return read;
}
console.log("start");
try {
  console.log(pick()());
} catch (e) {
  console.log(String(e));
}
const reader = read as () => number;
try {
  console.log("cast", reader());
} catch (e) {
  console.log(String(e));
}
const viaArrow = (() => {
  console.log("arrow body");
  return later + 1;
}) as () => number;
try {
  console.log("arrow", viaArrow());
} catch (e) {
  console.log(String(e));
}
const late = 4;
const later = 10;
console.log(pick()(), reader(), viaArrow());
