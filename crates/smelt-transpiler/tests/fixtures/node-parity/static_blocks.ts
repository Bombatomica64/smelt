// `static { .. }` blocks run once, when the class definition is evaluated, in
// source order with the static field initializers, with `this` bound to the
// class. They were refused.
const log: string[] = [];
class Registry {
  static names: string[] = [];
  static total: number;
  static {
    Registry.names.push("init");
    Registry.total = Registry.names.length * 10;
    log.push("block 1");
  }
  static later = Registry.names.length;
  static {
    this.names.push("second");
    const local = this.later + 1;
    log.push(`block 2 ${local}`);
  }
}
log.push("after class");
function main(): void {
  console.log(Registry.names.join(","), Registry.total, Registry.later);
  console.log(log.join("; "));
}

main();
