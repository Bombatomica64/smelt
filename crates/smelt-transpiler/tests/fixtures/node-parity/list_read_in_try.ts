// A typed read of a list that erased code wrote another kind of value into,
// directly inside a `try`: its error is that `try`'s to catch.
function put(xs: unknown[], value: unknown): void {
  xs.push(value);
}
function kind(error: unknown): string {
  return error instanceof TypeError ? "TypeError" : "other";
}

function caught(): string {
  const xs: number[] = [1];
  try {
    put(xs, "s");
    const last = xs[xs.length - 1];
    return "read " + last.toFixed(1);
  } catch (error) {
    return "caught " + kind(error);
  }
}
console.log(caught());

function cleaned(): string {
  const xs: number[] = [1];
  const log: string[] = [];
  try {
    try {
      put(xs, "s");
      log.push(xs[1].toFixed(1));
    } finally {
      log.push("finally");
    }
    log.push("unreached");
  } catch (error) {
    log.push(kind(error));
  }
  return log.join();
}
console.log(cleaned());

function nested(): string {
  const xs: number[] = [1];
  const log: string[] = [];
  try {
    try {
      put(xs, "s");
      log.push(xs[1].toFixed(1));
    } catch (error) {
      log.push("inner " + kind(error));
      log.push(xs[1].toFixed(2));
    }
    log.push("unreached");
  } catch (error) {
    log.push("outer " + kind(error));
  }
  return log.join();
}
console.log(nested());

// The call comes after the read in the source, and before it on the back edge.
function looped(): string {
  const xs: number[] = [1, 2];
  let sum = 0;
  let index = 0;
  try {
    while (index < 5) {
      sum += Number(xs[index].toFixed(0));
      index += 1;
      if (index === 2) put(xs, "s");
    }
    return "read all";
  } catch (error) {
    return index + " " + sum + " " + kind(error);
  }
}
console.log(looped());

function throughClosure(xs: number[], late: () => void): string {
  try {
    const first = xs[0].toFixed(0);
    late();
    return first + xs[0].toFixed(0);
  } catch (error) {
    return "closure " + kind(error);
  }
}
const shared: number[] = [1];
console.log(throughClosure(shared, () => {
  const view: unknown[] = shared;
  view[0] = "s";
}));

class Holder {
  items: number[] = [1];
  total(): string {
    try {
      put(this.items, "s");
      let sum = 0;
      for (const item of this.items) sum += Number(item.toFixed(0));
      return "sum " + sum;
    } catch (error) {
      return "field " + kind(error);
    }
  }
}
console.log(new Holder().total());

function direct(xs: number[]): string {
  const view: unknown[] = xs;
  try {
    view[0] = "s";
    return xs[0].toFixed(1);
  } catch (error) {
    return "store " + kind(error);
  }
}
console.log(direct([1]));

async function later(xs: number[], wait: Promise<void>): Promise<string> {
  try {
    const first = xs[0].toFixed(0);
    await wait;
    return first + xs[0].toFixed(0);
  } catch (error) {
    return "await " + kind(error);
  }
}
async function main(): Promise<void> {
  const list: number[] = [1];
  const view: unknown[] = list;
  const pending = later(list, Promise.resolve());
  view[0] = "s";
  console.log(await pending);
}
void main();

// The list is compared, not read, and a good value written that way is read.
const plain: number[] = [1];
try {
  put(plain, 2);
  console.log(plain[1].toFixed(1), plain === shared);
} catch (error) {
  console.log("unreached", kind(error));
}
