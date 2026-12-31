type Wrap = <T>(value: T) => T[];
type Pair = <A, B>(left: A, right: B) => [B, A];

// The function has a `T` of its own beside the one of the type it returns.
function wrapper<T>(seen: T[], first: T): Wrap {
  seen.push(first);
  return (value) => [value];
}

function swap(times: number): Pair {
  console.log("swap", times);
  return (left, right) => [right, left];
}

const seen: string[] = [];
const numbers = wrapper(seen, "a")(7);
const texts = wrapper(seen, "b")("x");
console.log(numbers[0] + 1, texts[0].toUpperCase(), seen);
const pair = swap(2)("one", 1);
console.log(pair[0] + 1, pair[1].length);
export {};
