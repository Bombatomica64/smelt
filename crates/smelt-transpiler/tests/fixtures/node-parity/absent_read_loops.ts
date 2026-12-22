// A loop known to run its body at least once (a non-empty array literal, a
// first test that holds, `while (true)`, `do … while`) assigns what its first
// iteration assigns on every way it ends.
let last: number;
let count: number;
let found: string;
let rounds: number;
const size = 3;

function show(): void {
  console.log(`${lastValue()} ${countValue()} ${foundValue()} ${roundsValue()}`);
}
function lastValue(): number {
  return last;
}
function countValue(): number {
  return count;
}
function foundValue(): string {
  return found;
}
function roundsValue(): number {
  return rounds;
}

for (const value of [4, 5, 6]) {
  last = value;
}
for (let i = 0; i < size; i++) {
  count = i + 1;
}
while (true) {
  found = "yes";
  if (found.length > 0) {
    break;
  }
}
do {
  rounds = 1;
} while (rounds < 0);
show();
