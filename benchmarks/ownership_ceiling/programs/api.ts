// A JSON API for tickets: route, parse the body, check it, change the store, write the answer as JSON.
type Priority = 'low' | 'normal' | 'high';
type State = 'open' | 'doing' | 'done';
interface Comment { author: string; text: string; at: number }
interface Ticket {
  id: string;
  title: string;
  body: string;
  priority: Priority;
  state: State;
  assignee: string | null;
  tags: string[];
  comments: Comment[];
  createdAt: number;
  updatedAt: number;
}
interface NewTicket { title: string; body: string; priority: Priority; tags: string[] }
interface TicketPatch { state?: State; assignee?: string | null; priority?: Priority }
interface ApiRequest { method: string; path: string; body: string }
interface ApiResponse { status: number; body: string }

class HttpError extends Error {
  constructor(readonly status: number, message: string) { super(message); }
}

class TicketStore {
  private readonly tickets = new Map<string, Ticket>();
  private nextId = 1;
  private clock = 1_798_761_600_000;
  private now(): number { return (this.clock += 250); }
  get size(): number { return this.tickets.size; }
  create(input: NewTicket): Ticket {
    const at = this.now();
    const ticket: Ticket = {
      id: `T-${this.nextId++}`, title: input.title.trim(), body: input.body, priority: input.priority, state: 'open',
      assignee: null, tags: input.tags.map((tag) => tag.toLowerCase()), comments: [], createdAt: at, updatedAt: at,
    };
    this.tickets.set(ticket.id, ticket);
    return ticket;
  }
  get(id: string): Ticket {
    const ticket = this.tickets.get(id);
    if (ticket === undefined) throw new HttpError(404, `no ticket ${id}`);
    return ticket;
  }
  patch(id: string, patch: TicketPatch): Ticket {
    const ticket = this.get(id);
    if (patch.state !== undefined) ticket.state = patch.state;
    if (patch.assignee !== undefined) ticket.assignee = patch.assignee;
    if (patch.priority !== undefined) ticket.priority = patch.priority;
    ticket.updatedAt = this.now();
    return ticket;
  }
  comment(id: string, author: string, text: string): Ticket {
    const ticket = this.get(id);
    ticket.comments.push({ author, text, at: this.now() });
    ticket.updatedAt = this.now();
    return ticket;
  }
  remove(id: string): void {
    if (!this.tickets.delete(id)) throw new HttpError(404, `no ticket ${id}`);
  }
  search(query: Map<string, string>): Ticket[] {
    const state = query.get('state');
    const tag = query.get('tag');
    const limit = Number(query.get('limit') ?? '20');
    return [...this.tickets.values()]
      .filter((ticket) => (state === undefined || ticket.state === state) && (tag === undefined || ticket.tags.includes(tag)))
      .sort((a, b) => b.updatedAt - a.updatedAt)
      .slice(0, limit);
  }
}

function parseQuery(text: string): Map<string, string> {
  const query = new Map<string, string>();
  for (const part of text.split('&')) {
    if (part === '') continue;
    const [key, value] = part.split('=');
    query.set(key!, decodeURIComponent(value ?? ''));
  }
  return query;
}

function checkNew(input: NewTicket): NewTicket {
  if (input.title.trim().length === 0) throw new HttpError(400, 'title is empty');
  if (input.title.length > 120) throw new HttpError(400, 'title is too long');
  if (input.tags.length > 8) throw new HttpError(400, 'too many tags');
  return input;
}

function summary(ticket: Ticket) {
  return { id: ticket.id, title: ticket.title, state: ticket.state, priority: ticket.priority, tags: ticket.tags, comments: ticket.comments.length };
}

class Api {
  served = 0;
  constructor(private readonly store: TicketStore) {}
  handle(request: ApiRequest): ApiResponse {
    this.served++;
    try {
      return this.route(request);
    } catch (error) {
      if (error instanceof HttpError) return json(error.status, { error: error.message });
      return json(500, { error: 'internal' });
    }
  }
  private route(request: ApiRequest): ApiResponse {
    const [path, queryText] = request.path.split('?');
    const parts = path!.split('/').filter((part) => part.length > 0);
    if (parts[0] !== 'tickets') throw new HttpError(404, 'no such path');
    const id = parts[1];
    if (id === undefined) {
      if (request.method === 'POST') return json(201, this.store.create(checkNew(JSON.parse(request.body) as NewTicket)));
      if (request.method === 'GET') {
        const found = this.store.search(parseQuery(queryText ?? ''));
        return json(200, { count: found.length, items: found.map(summary) });
      }
    } else if (parts[2] === 'comments' && request.method === 'POST') {
      const input = JSON.parse(request.body) as { author: string; text: string };
      return json(201, this.store.comment(id, input.author, input.text));
    } else if (request.method === 'GET') {
      return json(200, this.store.get(id));
    } else if (request.method === 'PATCH') {
      return json(200, this.store.patch(id, JSON.parse(request.body) as TicketPatch));
    } else if (request.method === 'DELETE') {
      this.store.remove(id);
      return { status: 204, body: '' };
    }
    throw new HttpError(405, `${request.method} not allowed`);
  }
}

function json<T>(status: number, value: T): ApiResponse { return { status, body: JSON.stringify(value) }; }

let seed = 7;
function random(limit: number): number {
  seed = (seed * 48271) % 2147483647;
  return seed % limit;
}
const words = ['printer', 'login', 'invoice', 'slow', 'crash', 'export', 'mobile', 'café', 'search', 'password'];
const people = ['ada', 'grace', 'linus', 'edsger'];
function sentence(length: number): string {
  const list: string[] = [];
  for (let i = 0; i < length; i++) list.push(words[random(words.length)]!);
  return list.join(' ');
}
function nextRequest(count: number): ApiRequest {
  const id = `T-${1 + random(count + 5)}`;
  const kind = random(20);
  if (kind < 3) return { method: 'POST', path: '/tickets', body: JSON.stringify({ title: sentence(4), body: sentence(25), priority: 'normal', tags: [words[random(10)]!, 'Web'] }) };
  if (kind < 10) return { method: 'GET', path: `/tickets/${id}`, body: '' };
  if (kind < 11) return { method: 'GET', path: `/tickets?state=open&tag=${words[random(10)]!}&limit=10`, body: '' };
  if (kind < 15) return { method: 'PATCH', path: `/tickets/${id}`, body: JSON.stringify({ state: 'doing', assignee: people[random(4)]! }) };
  if (kind < 19) return { method: 'POST', path: `/tickets/${id}/comments`, body: JSON.stringify({ author: people[random(4)]!, text: sentence(8) }) };
  return { method: 'DELETE', path: `/tickets/${id}`, body: '' };
}

const store = new TicketStore();
const api = new Api(store);
const statuses = new Map<number, number>();
let bytes = 0;
let created = 0;
for (let i = 0; i < 30000; i++) {
  const request = nextRequest(created);
  const response = api.handle(request);
  if (response.status === 201 && request.path === '/tickets') created++;
  statuses.set(response.status, (statuses.get(response.status) ?? 0) + 1);
  bytes += response.body.length;
}
console.log([...statuses].sort((a, b) => a[0] - b[0]).map(([status, count]) => `${status}:${count}`).join(' '));
console.log(bytes, store.size, api.served);
console.log(api.handle({ method: 'GET', path: '/tickets?limit=2', body: '' }).body);
