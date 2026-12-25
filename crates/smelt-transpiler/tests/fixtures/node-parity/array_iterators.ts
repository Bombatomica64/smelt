// An array iterator is a position on the array it was made from: it takes
// nothing out, sees later changes until it finishes, and stays finished.
const letters: string[] = ["a", "b", "c"];
const values = letters.values();
console.log(values.next().value, letters.join(), letters.length);
letters.push("d");
console.log(values.next().value, values.next().value, values.next().value);
console.log(values.next().done, letters.join());
letters.push("e");
console.log(values.next().done, letters.length);

const positions = letters.keys();
console.log(positions.next().value, positions.next().value);
for (const position of positions) console.log("position", position);
console.log(positions.next().done);

const pairs = letters.entries();
const opening = pairs.next();
if (!opening.done) console.log(opening.value[0], opening.value[1]);
const [second, third] = [...pairs];
console.log(second[0], second[1], third[0], third[1], [...pairs].length);

const bySymbol = letters[Symbol.iterator]();
bySymbol.next();
console.log([...bySymbol].join("|"), [...bySymbol].length, letters.length);

// Two iterators over one array keep their own positions.
const left = letters.values();
const right = letters.values();
left.next();
left.next();
console.log(left.next().value, right.next().value);

// A loop goes on where next() stopped, and one left early closes nothing.
const shared = letters.values();
for (const letter of shared) {
  if (letter === "b") break;
}
for (const letter of shared) console.log("rest", letter);

// Destructuring takes from the front; `Array.from` takes what is left.
const numbers: number[] = [1, 2, 3, 4, 5];
const [one, two] = numbers.values();
console.log(one, two, numbers.length);
const tail = numbers.values();
tail.next();
console.log(Array.from(tail).join(), Array.from(numbers.keys()).join());
console.log(Array.from(numbers.entries(), ([index, value]) => index * value).join());

// Removing from the array moves what the iterator reads next.
const queue: number[] = [10, 20, 30, 40];
const taken = queue.values();
taken.next();
queue.shift();
console.log(taken.next().value, queue.join());
queue.length = 0;
console.log(taken.next().done);
queue.push(1, 2, 3, 4, 5);
console.log(taken.next().done);

// The array grows while the loop over its pairs runs.
function growWhileWalking(growing: number[]): string {
  for (const [index, value] of growing.entries()) {
    if (growing.length < 5) growing.push(index + value);
  }
  return growing.join();
}
console.log(growWhileWalking([1, 2]));

// The iterator is passed on and advanced elsewhere.
function skip(source: IterableIterator<number>, count: number): number {
  let last = -1;
  for (let turn = 0; turn < count; turn++) {
    const step = source.next();
    if (step.done) return last;
    last = step.value;
  }
  return last;
}
const walked = numbers.values();
console.log(skip(walked, 2), skip(walked, 1), skip(walked, 9), numbers.join());

class Track {
  private readonly names: string[] = ["x", "y", "z"];
  private readonly cursor = this.names.values();
  advance(): string {
    const step = this.cursor.next();
    return step.done ? "end" : step.value;
  }
  count(): number {
    return this.names.length;
  }
}
const track = new Track();
console.log(track.advance(), track.advance(), track.advance(), track.advance(), track.count());

// An array read straight off a literal, a set and a map made from iterators.
console.log([7, 8, 9].values().next().value);
const byPosition: Map<number, string> = new Map(letters.entries());
console.log(new Set(numbers.values()).size, byPosition.get(1));
console.log(Math.max(...numbers.values()), [...numbers.keys(), ...numbers.values()].length);
