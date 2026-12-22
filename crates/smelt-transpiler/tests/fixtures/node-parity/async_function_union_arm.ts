// An `async` function value passed where a union of function types is
// expected lands in the arm that returns its promise.

type Sync = (input: string) => string;
type Later = (input: string) => Promise<string>;
type Handler = Sync | Later;

class Chain {
  handlers: Handler[] = [];
  add(handler: Handler): Chain {
    this.handlers.push(handler);
    return this;
  }
}

const upper: Sync = (input) => input.toUpperCase();
const slow: Later = async (input) => input + "!";
async function later(input: string): Promise<string> {
  return input + "?";
}

const chain = new Chain().add(upper).add(slow).add(later);
console.log(chain.handlers.length);

function first(...handlers: Handler[]): Handler {
  return handlers[0];
}
console.log(first(slow, upper) === slow, first(later) === later);

const pending: Promise<string>[] = [slow("a"), later("b")];
Promise.all(pending).then((values) => console.log(values.join(",")));
