// A call through a union of function types that take the same parameters
// runs whichever arm the value holds and answers that arm's result.

type Sync = (input: string) => string;
type Later = (input: string) => Promise<string>;
type Handler = Sync | Later;

function label(handler: Handler, input: string): string {
  const out = handler(input);
  return typeof out === "string" ? out : "pending";
}

async function settle(handler: Handler, input: string): Promise<string> {
  const out = handler(input);
  return typeof out === "string" ? "now " + out : "later " + (await out);
}

const upper: Sync = (input) => input.toUpperCase();
const slow: Later = async (input) => input + "!";

console.log(label(upper, "a"), label(slow, "b"));

const handlers: Handler[] = [slow, upper];
console.log(handlers.map((handler) => label(handler, "c")).join(","));

class Small {
  size: number;
  constructor(size: number) {
    this.size = size;
  }
}
class Named {
  name: string;
  constructor(name: string) {
    this.name = name;
  }
}

type Make = ((n: number) => Small) | ((n: number) => Named);

function describe(make: Make): string {
  const made = make(3);
  return made instanceof Small ? "small " + made.size : "named " + made.name;
}

function small(n: number): Small {
  return new Small(n);
}
function named(n: number): Named {
  return new Named("n" + n);
}
console.log(describe(small), describe(named));

settle(slow, "d").then((first) =>
  settle(upper, "e").then((second) => console.log(first, second)),
);
