export class Base {
  say(text: string): string { return "base " + text; }
  async later(text: string): Promise<string> { return "base " + text; }
  *each(text: string): Generator<string> { yield "base " + text; }
  async both(): Promise<string> { return this.say("in") + (await this.later("in")); }
}
export async function run(b: Base): Promise<string> { return b.say("a") + " " + (await b.later("a")) + " " + [...b.each("a")].join() + (await b.both()); }
