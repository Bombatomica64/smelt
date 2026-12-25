export function report(label: string, value: number): void {
  console.log("Python", label, value);
}

export function count(limit: number): void {
  for (let i = 0; i < limit; i++) {
    console.log(i);
  }
}
