export class NotFound extends Error {}

export function causeOf(error: NotFound): string {
  return String(error.cause);
}
