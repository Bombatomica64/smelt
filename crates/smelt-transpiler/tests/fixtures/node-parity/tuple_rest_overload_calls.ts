// Overloaded call signatures whose rest parameter is a fixed tuple, and an
// intersection of a type with a type parameter bounded by it.

type Sync = (input: string) => string;
type Later = (input: string) => Promise<string>;
type H = Sync | Later;
// A handler over any input type; `HandlerOf<string>` is `H`.
type HandlerOf<In> = ((input: In) => string) | ((input: In) => Promise<string>);

class Routes {
  kind: string;
  entries: string[];
  constructor(kind: string, entries: string[]) {
    this.kind = kind;
    this.entries = entries;
  }
}
class Pair {
  first: string;
  second: string;
  constructor(first: string, second: string) {
    this.first = first;
    this.second = second;
  }
}
class Triple {
  names: string[];
  constructor(names: string[]) {
    this.names = names;
  }
}

interface Route {
  // two handlers; the first is narrowed by a type parameter bounded by a
  // handler over a sibling type parameter
  <In extends string = string, M extends HandlerOf<In> = HandlerOf<In>>(
    ...handlers: [HandlerOf<In> & M, HandlerOf<In>]
  ): Pair;
  // a path and one handler
  (path: string, handler: H): Routes;
  // a path and three handlers
  (path: string, ...handlers: [H, H, H]): Triple;
}

function label(handler: H, input: string): string {
  const out = handler(input);
  return typeof out === "string" ? out : "async";
}

function routeImpl(first: string | H, ...rest: H[]): Pair | Triple | Routes {
  if (typeof first !== "string") {
    return new Pair(label(first, "x"), label(rest[0], "y"));
  }
  if (rest.length === 3) {
    return new Triple(rest.map((h) => label(h, first)));
  }
  return new Routes("one", [first + "=" + label(rest[0], first)]);
}

function makeRoute(): Route {
  return routeImpl as Route;
}

class Single {
  name: string;
  constructor(name: string) {
    this.name = name;
  }
}
class Counted {
  name: string;
  count: number;
  constructor(name: string, count: number) {
    this.name = name;
    this.count = count;
  }
}

interface Tag {
  // exactly one argument
  (...args: [string]): Single;
  // exactly two arguments
  (...args: [string, number]): Counted;
}

function tagImpl(name: string, count?: number): Single | Counted {
  return count === undefined ? new Single(name) : new Counted(name, count);
}

function makeTag(): Tag {
  return tagImpl as Tag;
}

const route = makeRoute();
const upper: Sync = (input) => input.toUpperCase();
const twice: Sync = (input) => input + input;
const one = route("/a", upper);
console.log(one.kind, one.entries[0]);
const pair = route(upper, twice);
console.log(pair.first, pair.second);
const triple = route("/b", twice, upper, twice);
console.log(triple.names.join(","));

const tag = makeTag();
const single = tag("solo");
console.log(single.name);
const counted = tag("many", 3);
console.log(counted.name, counted.count);
