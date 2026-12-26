// Calls whose destination and implementation are typed differently.

// Typed from end to end.
function add(left: number, right: number): number {
  return left + right;
}

// An erased implementation whose answer the caller converts to `number`.
function largest(values: any): any {
  let best = values[0];
  for (const value of values) {
    if (value > best) {
      best = value;
    }
  }
  return best;
}

// A closure over its function's own type parameter.
function repeated<T>(items: T[], times: number): T[] {
  const copy = (list: T[]): T[] => [...list];
  const result: T[] = [];
  for (let round = 0; round < times; round++) {
    result.push(...copy(items));
  }
  return result;
}

// Its body reads into a `T` (a list of it may be the text), so Rust gets no generic; the
// `string` stays typed.
function tag<T>(value: T): string {
  return typeof value === "string" ? "text" : `${value ?? [value]}`;
}

function parsePort(text: string): number {
  const port = Number(text);
  if (Number.isNaN(port)) {
    throw new Error(`not a port: ${text}`);
  }
  return port;
}

// A function value that can throw, called under a handler.
function attempt(parse: (text: string) => number, text: string): string {
  try {
    return `port ${parse(text)}`;
  } catch (error) {
    return error instanceof Error ? error.message : "unknown";
  }
}

const sum: number = add(1, 2);
const best: number = largest([3, 9, 4]);
console.log(sum, best, add(sum, best));
console.log(repeated(["a", "b"], 2).join(","), repeated([1], 3).length);
console.log(attempt(parsePort, "80"), attempt(parsePort, "http"));
console.log(tag("a"), tag(7));
