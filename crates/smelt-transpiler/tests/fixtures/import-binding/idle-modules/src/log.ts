let lines = "";
export function note(line: string): void {
  lines += line;
}
export function seen(): string {
  return lines;
}
note("log;");
