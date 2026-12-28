class Base {
  say(text: string, times?: number): number { return times === undefined ? -1 : times; }
  async later(text: string, times?: number): Promise<number> { return times ?? -1; }
  *each(text: string, times?: number): Generator<number> { yield times ?? -1; }
  twice(): number { return this.say("a") * 10 + this.say("a", 3); }
}
class Mid extends Base { }
class Other extends Mid {
  override say(...all: any[]): number { return all.length; }
  override async later(...all: any[]): Promise<number> { return all.length; }
  override *each(...all: any[]): Generator<number> { yield all.length; }
}
class Args extends Base {
  override say(text: string, times?: number): number { return arguments.length; }
}
class Tail extends Base {
  override say(text: string, ...more: any[]): number { return 100 + more.length; }
}
async function run(b: Base) {
  console.log(b.say("a"), b.say("a", undefined), b.say("a", 2), b.twice());
  console.log(await b.later("a"), await b.later("a", 1));
  for (const x of b.each("a")) console.log(x);
}
function mid(m: Mid) { return m.say("q"); }
export async function main() {
  for (const b of [new Base(), new Mid(), new Other(), new Args(), new Tail()]) await run(b);
  console.log(mid(new Other()), mid(new Mid()), new Other().say("z"));
}
