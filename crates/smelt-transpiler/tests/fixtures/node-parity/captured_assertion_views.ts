// `const view = x as T` holds `x` itself, so a member it lacks is missing, also
// where a closure, or a closure in a closure, reads the view.
type Options = Record<string, string>;
interface Shape {
  name: string;
}
function attempt(name: string, read: () => unknown): void {
  try {
    console.log(name, String(read()));
  } catch (error) {
    console.log(name, "threw", error instanceof TypeError, (error as Error).message);
  }
}
function local(x: unknown): string {
  const view = x as Options;
  return view.k || "none";
}
function captured(x: unknown): string {
  const view = x as Options;
  const read = () => view.k || "none";
  return read();
}
function nested(x: unknown): string {
  const view = x as Options;
  const outer = () => {
    const inner = () => view.k || "none";
    return inner();
  };
  return outer();
}
function parameter(view: Options): () => string {
  return () => view.k || "none";
}
function nestedParameter(view: Options): string {
  const outer = () => {
    const inner = () => view.k ?? "nullish";
    return inner();
  };
  return outer();
}
function declared(x: unknown): string {
  const view = x as Options;
  function read(): string {
    return view.k ?? "nullish";
  }
  const again = function (): string {
    return typeof view.k;
  };
  return read() + again();
}
function tested(x: unknown): string {
  const view = x as Shape;
  const read = () => (view ? "there" : "gone");
  return read();
}
function shape(x: unknown): string {
  const view = x as Shape;
  const read = () => view.name;
  return read();
}
const missing: unknown = JSON.parse('{"n":"1"}');
const full: unknown = JSON.parse('{"k":"key","name":"shape"}');
const nothing: unknown = JSON.parse("null");
attempt("local", () => local(missing) + local(full));
attempt("captured", () => captured(missing) + captured(full));
attempt("nested", () => nested(missing) + nested(full));
attempt("parameter", () => parameter(missing as Options)() + parameter(full as Options)());
attempt("nested parameter", () => nestedParameter(missing as Options) + nestedParameter(full as Options));
attempt("declared", () => declared(missing) + declared(full));
attempt("tested", () => tested(full) + tested(nothing));
attempt("shape", () => shape(full));
attempt("null member", () => (null as unknown as { a: number }).a);
attempt("undefined member", () => (undefined as unknown as { a: number }).a);
attempt("null shape", () => (null as unknown as Shape).name);
