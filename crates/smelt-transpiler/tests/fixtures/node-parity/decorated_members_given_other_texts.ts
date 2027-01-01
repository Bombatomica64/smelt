// The same members reached by code without types, which passes other texts.
type Mode = "on" | "off";
type Say = (this: any, mode: Mode) => string;
function typed(value: Say, _context: ClassMethodDecoratorContext): Say {
  return function (this: any, mode: Mode): string { return `<${value.call(this, mode)}>`; };
}
class Switch {
  last: Mode = "off";
  @typed static say(mode: Mode): string { return "static " + mode; }
  @typed run(mode: Mode): string { const was = this.last; this.last = mode; return was + ">" + mode; }
  plain(mode: Mode): string { const was = this.last; this.last = mode; return was + ">" + mode; }
  static quiet(mode: Mode): string { return "quiet " + mode; }
}
const known = new Switch();
console.log(known.run("on"), Switch.say("on"), Switch.quiet("off"), known.plain("off"));
const loose: any = new Switch();
console.log(loose.run("dim"), loose.last, loose.plain("dark"), loose.last);
const type: any = Switch;
console.log(type.quiet("dim"), type.say("dim"));
export {};
