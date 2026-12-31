// A property of a generic object holds what a wider type wrote. A use that needs the
// type the object was built with throws where Node computes with the other value.
class Holder<V> {
  value: V;
  constructor(value: V) {
    this.value = value;
  }
  get(): V {
    return this.value;
  }
}
function attempt(name: string, run: () => string): void {
  try {
    console.log(name, run());
  } catch (error) {
    console.log(name, error instanceof TypeError, String(error));
  }
}
const holder = new Holder<number>(1);
const wide: Holder<unknown> = holder;
wide.value = "free";
attempt("any value", () => `${holder.value} ${wide.get()}`);
attempt("arithmetic", () => String(holder.value * 2));
attempt("argument", () => String(Math.max(holder.value, 1)));
attempt("answer", () => String(holder.get()));
wide.value = 3;
attempt("again", () => String(holder.value * holder.get()));
