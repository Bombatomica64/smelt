interface Runner { rows: unknown }
class Fast { count = 0; get rows(): unknown { this.count += 1; return [1, 2]; } }
const fast = new Fast();
const runner: Runner = fast;
console.log(runner.rows, fast.count);
