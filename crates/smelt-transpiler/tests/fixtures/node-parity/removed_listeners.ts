// A listener is one function, whatever holds it: `off` finds the one `on` was
// given, through a closure, an adapter of fewer parameters and an erased call.
type Listener = (...args: any[]) => void;
type Counter = (n: number) => void;

class Emitter {
  list: Listener[] = [];
  on(listener: Listener): void {
    this.list.push(listener);
  }
  off(listener: Listener): number {
    this.list = this.list.filter((x) => x !== listener);
    return this.list.length;
  }
  // Two closures deep.
  offIn(rounds: number[], listener: Listener): number {
    rounds.forEach(() => {
      this.list = this.list.filter((x) => x !== listener);
    });
    return this.list.length;
  }
  // Compared by the function it is handed to.
  count(listener: Listener): number {
    return this.list.filter((x) => isSame(x, listener)).length;
  }
  // Only called, so only borrowed.
  relay(listener: Listener): void {
    listener(this.list.length, "relayed");
  }
  emit(...args: any[]): void {
    this.list.forEach((x) => x(...args));
  }
}

function isSame(left: Listener, right: Listener): boolean {
  return left === right;
}

class Counters {
  list: Counter[] = [];
  on(counter: Counter): void {
    this.list.push(counter);
  }
  off(counter: Counter): number {
    this.list = this.list.filter((x) => x !== counter);
    return this.list.length;
  }
  arities(counter: Counter): number[] {
    return [1, 2].map((n) => n * counter.length);
  }
  relay(counter: Counter): void {
    counter(this.list.length);
  }
}

const quiet = (): void => {
  console.log("quiet");
};
const one = (n: number): void => {
  console.log("one", n);
};
const many = (...args: any[]): void => {
  console.log("many", args.length);
};

const emitter = new Emitter();
emitter.on(quiet);
emitter.on(one);
emitter.on(many);
emitter.emit(7, 8);
console.log(emitter.count(one), emitter.count(() => {}));
console.log(emitter.off(quiet), emitter.off(quiet));
console.log(emitter.offIn([1, 2], one));
emitter.relay(many);
emitter.relay(quiet);
console.log(emitter.off(emitter.list[0]!));

const counters = new Counters();
counters.on(quiet);
counters.on(one);
console.log(counters.off(quiet), counters.off(quiet), counters.off(one));
console.log(counters.arities(quiet), counters.arities(one));
counters.relay(one);

// The methods, called erased.
const erased: any = new Emitter();
erased.on(one);
erased.on(many);
console.log(erased.count(one), erased.off(one), erased.off(one));
erased.relay(many);
erased.relay(one);
console.log(erased.offIn([1], many));

// A listener beside a string: narrowed, it is still itself.
function removed(from: Emitter, listener: Listener | string): number {
  if (typeof listener === "string") return -1;
  from.relay(listener);
  return from.off(listener);
}
const last = new Emitter();
last.on(one);
console.log(removed(last, "one"), removed(last, one));
