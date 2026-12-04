// A promise job never lets a throw escape: it rejects the promise the job
// settles. A callback handed to an erased promise's `then` crosses an
// infallible callable ABI, so its throw takes Smelt's panic route; the
// reaction must still reject (Hono's `json()` is
// `cachedBody('text').then((text) => JSON.parse(text))`, and a bad request
// body used to end the server process instead of reaching `onError`).
class BodyReader {
  private cache: { [key: string]: Promise<string> } = {};
  private readonly raw: string;

  constructor(raw: string) {
    this.raw = raw;
  }

  cachedBody(key: string): any {
    const cached = this.cache[key];
    if (cached) {
      return cached;
    }
    this.cache[key] = Promise.resolve(this.raw);
    return this.cache[key];
  }

  json(): Promise<unknown> {
    return this.cachedBody('text').then((text: string) => JSON.parse(text));
  }

  checked(): Promise<string> {
    return this.cachedBody('text').then((text: string): string => {
      if (text === 'boom') {
        throw 'thrown string';
      }
      return 'ok ' + text;
    });
  }
}

function describe(err: unknown): string {
  return err instanceof Error ? 'Error ' + err.name : 'value ' + String(err);
}

function parse(raw: string): Promise<string> {
  return new BodyReader(raw)
    .json()
    .then((value: unknown): string => 'parsed ' + typeof value)
    .catch((err: unknown): string => 'caught ' + describe(err));
}

async function main(): Promise<void> {
  console.log(await parse('{"a":1}'));
  console.log(await parse('{bad json'));
  console.log(await parse(''));
  const reader = new BodyReader('boom');
  try {
    console.log(await reader.checked());
  } catch (err: unknown) {
    console.log('awaited ' + describe(err));
  }
  console.log(await new BodyReader('fine').checked());
  console.log('done');
}

void main();
