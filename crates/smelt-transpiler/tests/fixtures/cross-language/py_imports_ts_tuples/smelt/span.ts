export function grown(start: number): [number, number] {
  const span: [number, number] = [start, start];
  span[1] += 2;
  return span;
}
export function width(span: [number, number]): number { return span[1] - span[0]; }
