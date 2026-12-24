interface Respond { respondWith(text: string): void; }
interface Wait { waitUntil(count: number): void; }
class Context {
  #ctx: Respond | Wait | undefined;
  constructor(ctx?: Respond | Wait) {
    this.#ctx = ctx;
  }
  get event(): Respond {
    if (this.#ctx && "respondWith" in this.#ctx) {
      return this.#ctx;
    }
    throw new Error("no event");
  }
  kind(): string {
    if (!this.#ctx) return "none";
    return "waitUntil" in this.#ctx ? "wait" : "respond";
  }
}
class Reply implements Respond {
  respondWith(text: string): void {
    console.log("reply", text);
  }
}
const spoken = new Context(new Reply());
spoken.event.respondWith("hi");
console.log(spoken.kind(), new Context().kind(), new Context({ waitUntil: () => undefined }).kind());
try {
  new Context({ waitUntil: () => undefined }).event.respondWith("never");
} catch (error) {
  console.log(error instanceof Error ? error.message : "?");
}
class Point {
  constructor(
    readonly x: number,
    readonly label?: string,
  ) {}
  size(): number {
    return this.x;
  }
}
class Holder {
  constructor(readonly point?: Point) {}
  has(): string {
    return this.point && "size" in this.point ? "size" : "no";
  }
}
console.log(new Holder(new Point(1)).has(), new Holder().has());
