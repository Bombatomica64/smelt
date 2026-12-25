interface Runner { run: (by: number) => number }
class Fast { count = 0; get run(): (by: number) => number { this.count += 1; return (by) => by * 2; } }
const fast = new Fast();
const runner: Runner = fast;
console.log(runner.run(4), fast.count);
