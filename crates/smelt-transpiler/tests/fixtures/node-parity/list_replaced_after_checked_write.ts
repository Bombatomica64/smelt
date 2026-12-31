function show(value: unknown[]): string { value.push("seen"); return value.join(); }
function run(xs: number[], ys: string[]): void {
  const grow = (): void => { xs = [...xs, 9]; };
  try {
    xs.push(1);
    xs = [7, 8];
  } catch {
    xs = [];
  }
  grow();
  console.log(xs.join(), show(ys));
}
run([1, 2], ["a"]);
