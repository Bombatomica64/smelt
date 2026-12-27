export class Base {
  say(text: string, times?: number): string { return text + String(times); }
  async later(text: string, times?: number): Promise<string> { return text + String(times); }
  both(): string { return this.say("in"); }
}
export function run(b: Base): string { return b.say("a") + " " + b.say("a", 3) + " " + b.both(); }
