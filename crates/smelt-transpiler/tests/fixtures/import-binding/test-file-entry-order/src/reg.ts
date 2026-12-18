const names: string[] = [];
export function register(n: string): void {
  names.push(n);
}
export function log(): string {
  return names.join(",");
}
register("reg");
