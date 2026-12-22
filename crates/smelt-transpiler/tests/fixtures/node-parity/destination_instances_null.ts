// A generic call whose argument may be `null`, or `undefined`, is instantiated
// at the wider type its destination asks for: the callee, told which absent
// value its `T` holds, reads the same one there.
class Box<T> {
  value: T;
  constructor(value: T) { this.value = value; }
}
type Wide = number | string | null;
type Either = number | string | undefined;
type Both = number | string | null | undefined;

const seen: string[] = [];

function kind<T>(value: T): string {
  return value === undefined ? "undefined" : value === null ? "null" : typeof value;
}
function boxed<T>(value: T): Box<T> { return new Box(value); }
function noted<T>(value: T): Box<T> {
  seen.push(kind(value));
  return new Box(value);
}
function passed<T>(value: T): Box<T> { return noted(value); }
function filled<T>(value: T, fallback: T): Box<T> { return new Box(value === null ? fallback : value); }

function maybeNull(value: number | null): Box<Wide> { return boxed(value); }
function notedNull(value: number | null): Box<Wide> { return noted(value); }
function passedNull(value: number | null): Box<Wide> { return passed(value); }
function notedUndefined(value: number | undefined): Box<Either> { return noted(value); }
function nullIntoBoth(value: number | null): Box<Both> { return passed(value); }
function undefinedIntoBoth(value: number | undefined): Box<Both> { return passed(value); }
function filledNull(value: number | null): Box<Wide> { return filled(value, 7); }

function told(value: Both): string {
  return value === undefined ? "undefined" : value === null ? "null" : typeof value + " " + String(value);
}

function show(name: string, box: Box<Wide>): void {
  const other = box;
  const before = told(box.value);
  other.value = "written";
  const written = told(box.value);
  other.value = null;
  console.log(name, before, written, told(box.value), box.value === null, typeof box.value);
}

for (const value of [null, 3]) {
  show("maybeNull", maybeNull(value));
  show("noted", notedNull(value));
  show("passed", passedNull(value));
  show("filled", filledNull(value));
  console.log("both", told(nullIntoBoth(value).value));
}
for (const value of [undefined, 4]) {
  const box = notedUndefined(value);
  console.log("undefined", told(box.value), box.value === undefined);
  console.log("both", told(undefinedIntoBoth(value).value));
}
console.log(seen);
