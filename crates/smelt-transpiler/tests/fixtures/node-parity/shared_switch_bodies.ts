// Several `case` labels that share one body.
function kind(text: string): string {
  switch (text) {
    case "a":
    case "b":
    case "c": {
      const seen = text + text;
      return "early " + seen;
    }
    case "x":
    case "y":
      return "late";
    default:
      return "none";
  }
}

// `default` in the middle, with labels before it and after it.
function middle(n: number): string {
  let out = "";
  switch (n) {
    case 1:
      out = "one";
      break;
    case 2:
    case 3:
    default:
      out = "rest " + n;
      break;
    case 4:
    case 5:
      out = "high";
  }
  return out;
}

// A shared body that runs into the next one, which has labels of its own.
function through(n: number): string {
  let out = "";
  switch (n) {
    case 1:
    case 2:
      out += "low ";
    case 3:
    case 4:
      out += "mid ";
      break;
    case 8:
    case 9:
      out += "nine ";
    default:
      out += "other ";
  }
  return out + n;
}

// `break`, `continue` and a labelled `continue` inside shared bodies.
function walk(rows: string[][]): string[] {
  const log: string[] = [];
  outer: for (const row of rows) {
    for (const cell of row) {
      switch (cell) {
        case "skip":
        case "pass":
          log.push("-" + cell);
          continue;
        case "row":
        case "line":
          log.push("next " + cell);
          continue outer;
        case "stop":
        case "end":
          if (row.length > 2) break outer;
          break;
        default:
          log.push(cell);
      }
      log.push("after " + cell);
    }
    log.push("row done");
  }
  return log;
}

// A `let` of the switch's scope that the next body reads too, one that a shared
// body declares for itself, and closures that keep them.
function scoped(items: string[]): string[] {
  const later: (() => string)[] = [];
  for (const item of items) {
    switch (item) {
      case "p":
      case "q":
        let held = item + "!";
        const own = held.length;
        later.push(() => held + own);
      case "r":
      case "s":
        if (item === "p" || item === "q") {
          held = held! + "?";
          later.push(() => held);
        } else {
          later.push(() => item);
        }
        break;
    }
    switch (item) {
      case "p":
      case "s":
        let count = item.length;
        count += 1;
        later.push(() => item + count++);
        later.push(() => item + count);
        break;
      case "r":
      case "q":
        const count2 = item + "2";
        later.push(() => count2);
    }
  }
  return later.map((read) => read());
}

// Untyped values: labels of one type, of several, and without a value.
function untyped(value: any): string {
  switch (value) {
    case "one":
    case "two":
      return "text";
    case 1:
    case 2.5:
      return "number";
    case "zero":
    case 0:
    case null:
    case undefined:
    case false:
      return "mixed";
    case true:
      return "yes";
  }
  return "other";
}

type Shape = { kind: "dot"; x: number } | { kind: "dash"; x: number } | { kind: "box"; w: number };
function size(shape: Shape): number {
  switch (shape.kind) {
    case "dot":
    case "dash":
      return shape.x;
    case "box":
      return shape.w * 10;
  }
}

function optional(text: string | undefined): number {
  switch (text) {
    case undefined:
    case "":
      return 0;
    case "\ud800":
    case "\udc00":
      return 1;
    default:
      return text!.length;
  }
}

// The first equal label decides.
function repeated(n: number): string {
  switch (n as number) {
    case 7:
    default:
      return "first";
    // @ts-ignore
    case 7:
    case 8:
      return "second";
  }
}

// A throw, a call and a loop inside a shared body.
function deep(op: string, xs: number[]): number {
  let total = 0;
  try {
    switch (op) {
      case "sum":
      case "add":
        for (const x of xs) {
          if (x < 0) break;
          total += x;
        }
        break;
      case "bad":
      case "worse":
        throw new Error(op);
      default:
        total = -1;
    }
    total += 100;
  } catch (error) {
    return (error as Error).message.length;
  }
  return total;
}

console.log(["a", "b", "c", "x", "y", "z"].map(kind));
console.log([1, 2, 3, 4, 5, 6].map(middle));
console.log([1, 2, 3, 4, 5, 9].map(through));
console.log(walk([["x", "skip", "row", "never"], ["pass", "end"], ["line", "y"], ["a", "b", "stop", "c"], ["d"]]));
console.log(scoped(["p", "r", "none", "q", "s"]));
console.log(["one", "two", 1, 2.5, "zero", 0, null, undefined, false, true, 3, {}].map(untyped));
console.log([size({ kind: "dot", x: 1 }), size({ kind: "dash", x: 2 }), size({ kind: "box", w: 3 })]);
console.log([undefined, "", "\ud800", "\udc00", "four"].map(optional));
console.log([6, 7, 8].map(repeated));
console.log([deep("sum", [1, 2, -1, 5]), deep("add", [4]), deep("bad", []), deep("worse", []), deep("?", [])]);
