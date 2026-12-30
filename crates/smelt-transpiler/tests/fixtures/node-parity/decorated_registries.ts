// Two classes share a registry; a decorator that may return a method; access.get.
// two classes share a registry; access; a decorator that may return
const registry = new Map<string, string[]>();
function command(owner: string) {
  return function (value: (this: any, ...args: any[]) => unknown, context: ClassMethodDecoratorContext): void {
    const names = registry.get(owner) ?? [];
    names.push(String(context.name));
    registry.set(owner, names);
  };
}
class Users { @command("cli") list(): string { return "users"; } @command("web") show(): string { return "user"; } }
class Items { @command("cli") all(): string { return "items"; } }
for (const [owner, names] of registry) console.log(owner, names.join());
function maybe(on: boolean) {
  return (value: (this: Probe) => number, context: ClassMethodDecoratorContext<Probe, (this: Probe) => number>): ((this: Probe) => number) | void => {
    if (on) return function (this: Probe): number { return value.call(this) + this.step; };
  };
}
const reads: (() => number)[] = [];
function peek(value: (this: Probe) => number, context: ClassMethodDecoratorContext<Probe, (this: Probe) => number>): void {
  reads.push(() => context.access.get(probe).call(probe));
}
class Probe { step = 5; @maybe(true) a(): number { return 1; } @maybe(false) b(): number { return 2; } @peek c(): number { return this.step; } }
const probe = new Probe();
console.log(probe.a(), probe.b(), reads.map((read) => read()).join(), new Users().list(), new Items().all());
export {};
