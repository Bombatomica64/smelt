function inBody(): number {
  class Above { take(below: Below): number { return below.thrice() + below.shared + below.root; } }
  class Root { root = 7; }
  class Shared extends Root { shared = 100; thrice(): number { return this.shared * 3; } }
  class Below extends Shared { count = 1; }
  return new Above().take(new Below());
}
console.log(inBody());
