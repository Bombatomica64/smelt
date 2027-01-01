// Modes that a decorator, a held method or untyped code passes on: known texts and others.
type Mode = "on" | "off";
type Say = (this: any, mode: Mode) => string;
const log: string[] = [];
function typed(value: Say, context: ClassMethodDecoratorContext): Say {
  log.push(String(context.name));
  return function (this: any, mode: Mode): string { return `<${value.call(this, mode)}>`; };
}
function flipped(value: Say, _context: ClassMethodDecoratorContext): Say {
  return function (this: any, mode: Mode): string { return value.call(this, mode === "on" ? "off" : "on"); };
}
function first(_value: undefined, _context: ClassFieldDecoratorContext): (mode: Mode) => Mode {
  return (mode) => (mode === "on" ? "off" : mode);
}
function kept(value: ClassAccessorDecoratorTarget<any, Mode>, _context: ClassAccessorDecoratorContext): ClassAccessorDecoratorResult<any, Mode> {
  return { get(this: any): Mode { return value.get.call(this); }, set(this: any, mode: Mode) { value.set.call(this, mode); } };
}
class Switch {
  last: Mode = "off";
  @typed static say(mode: Mode): string { return "static " + mode; }
  @flipped static flip(mode: Mode): string { return "flip " + mode; }
  @typed run(mode: Mode): string { const was = this.last; this.last = mode; return was + ">" + mode; }
  @first mode: Mode = "on";
  @kept accessor state: Mode = "on";
  @first static start: Mode = "on";
  plain(mode: Mode): string { const was = this.last; this.last = mode; return was + ">" + mode; }
}
console.log(log.join());
const one = new Switch();
const two = new Switch();
console.log(Switch.say("on"), Switch.flip("on"), one.run("on"), one.run("off"), one.mode, one.state, Switch.start);
one.state = "off";
console.log(one.state, two.state);
console.log(one.run.call(two, "on"), two.last, one.last, one.plain.call(two, "off"), two.last, one.last);
const held = one.run;
const say: Say = Switch.say;
console.log(held.call(two, "on"), two.last, say("off"), say.call(Switch, "on"));
export {};
