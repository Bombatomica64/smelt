// Updates of an element of a list of lists, through non-null assertions.
export {};
const grid: number[][] = [
  [1, 2],
  [3, 4],
];
grid[1]![0]! += 5;
grid[0]![1]!++;
grid[0]![0]! ||= 9;
console.log(grid.join("|"));
const t: (number | undefined)[] = [1];
t[0]! += 2;
console.log(t[0]);
