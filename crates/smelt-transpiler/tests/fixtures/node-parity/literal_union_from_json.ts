// The text of a union of string literals that comes in as JSON. Node does not look at
// it; the generated program refuses one that the type does not have where it is parsed,
// with an error that can be caught.
interface Dot { kind: "dot"; x: number }
interface Line { kind: "line"; x: number; to: number }
type Shape = Dot | Line;
type Mode = "fast" | "slow";
interface Job { mode: Mode; n: number }
function name(shape: Shape): string {
  return shape.kind === "dot" ? "a dot" : "a line";
}
function tried(run: () => string): string {
  try { return run(); } catch (error) { return error instanceof TypeError ? "TypeError" : "other"; }
}
console.log(tried(() => {
  const dot = JSON.parse('{"kind":"line","x":1}') as Dot;
  return `${dot.kind} ${dot.x} ${name(dot)}`;
}));
console.log(tried(() => {
  const job = JSON.parse('{"mode":"other","n":2}') as Job;
  return `${job.mode} ${job.n} ${job.mode === "fast"}`;
}));
console.log(tried(() => {
  const shape = JSON.parse('{"kind":"square","x":1}') as Shape;
  return `${shape.kind} ${shape.x}`;
}));
console.log(tried(() => {
  const jobs = JSON.parse('[{"mode":"slow","n":1},{"mode":"none","n":2}]') as Job[];
  return jobs.map((job) => job.mode).join();
}));
const line = JSON.parse('{"kind":"line","x":1,"to":2}') as Line;
console.log(name(line), line.kind, line);
const job = JSON.parse('{"mode":"fast","n":3}') as Job;
console.log(job.mode === "fast", job);
