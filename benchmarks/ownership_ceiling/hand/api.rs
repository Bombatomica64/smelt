// Hand-written port of api: serde types, UTF-8 text, a map of tickets, errors as values.
use serde::{Deserialize, Serialize};
use indexmap::IndexMap;
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Priority { Low, Normal, High }
#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum State { Open, Doing, Done }
#[derive(Serialize)]
struct Comment { author: String, text: String, at: u64 }
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Ticket { id: String, title: String, body: String, priority: Priority, state: State, assignee: Option<String>, tags: Vec<String>, comments: Vec<Comment>, created_at: u64, updated_at: u64 }
#[derive(Serialize, Deserialize)]
struct NewTicket { title: String, body: String, priority: Priority, tags: Vec<String> }
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct TicketPatch {
    #[serde(skip_serializing_if = "Option::is_none")] state: Option<State>,
    #[serde(skip_serializing_if = "Option::is_none")] assignee: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")] priority: Option<Priority>,
}
#[derive(Serialize, Deserialize)]
struct NewComment { author: String, text: String }
struct Request { method: &'static str, path: String, body: String }
struct Response { status: u16, body: String }
struct HttpError(u16, String);
#[derive(Serialize)]
struct Summary<'a> { id: &'a str, title: &'a str, state: State, priority: Priority, tags: &'a [String], comments: usize }
#[derive(Serialize)]
struct Found<'a> { count: usize, items: Vec<Summary<'a>> }
#[derive(Serialize)]
struct Problem<'a> { error: &'a str }

struct Store { tickets: IndexMap<String, Ticket>, next_id: u32, clock: u64 }
fn no_ticket(id: &str) -> HttpError { HttpError(404, format!("no ticket {id}")) }
impl Store {
    fn now(&mut self) -> u64 { self.clock += 250; self.clock }
    fn create(&mut self, input: NewTicket) -> &Ticket {
        let at = self.now();
        let id = format!("T-{}", self.next_id);
        self.next_id += 1;
        let ticket = Ticket { id: id.clone(), title: input.title.trim().to_owned(), body: input.body, priority: input.priority, state: State::Open, assignee: None,
            tags: input.tags.iter().map(|tag| tag.to_lowercase()).collect(), comments: Vec::new(), created_at: at, updated_at: at };
        self.tickets.entry(id).insert_entry(ticket).into_mut()
    }
    fn get(&self, id: &str) -> Result<&Ticket, HttpError> { self.tickets.get(id).ok_or_else(|| no_ticket(id)) }
    fn patch(&mut self, id: &str, patch: TicketPatch) -> Result<&Ticket, HttpError> {
        let ticket = self.tickets.get_mut(id).ok_or_else(|| no_ticket(id))?;
        if let Some(state) = patch.state { ticket.state = state; }
        if let Some(assignee) = patch.assignee { ticket.assignee = Some(assignee); }
        if let Some(priority) = patch.priority { ticket.priority = priority; }
        self.clock += 250;
        ticket.updated_at = self.clock;
        Ok(ticket)
    }
    fn comment(&mut self, id: &str, input: NewComment) -> Result<&Ticket, HttpError> {
        let ticket = self.tickets.get_mut(id).ok_or_else(|| no_ticket(id))?;
        ticket.comments.push(Comment { author: input.author, text: input.text, at: self.clock + 250 });
        self.clock += 500;
        ticket.updated_at = self.clock;
        Ok(ticket)
    }
    fn remove(&mut self, id: &str) -> Result<(), HttpError> { self.tickets.swap_remove(id).map(drop).ok_or_else(|| no_ticket(id)) }
    fn search(&self, query: &BTreeMap<String, String>) -> Vec<&Ticket> {
        let (state, tag) = (query.get("state"), query.get("tag"));
        let limit = query.get("limit").and_then(|l| l.parse().ok()).unwrap_or(20);
        let name = |s: State| match s { State::Open => "open", State::Doing => "doing", State::Done => "done" };
        let mut found: Vec<&Ticket> = self.tickets.values().filter(|t| state.is_none_or(|s| name(t.state) == s) && tag.is_none_or(|tag| t.tags.contains(tag))).collect();
        found.sort_by_key(|t| std::cmp::Reverse(t.updated_at));
        found.truncate(limit);
        found
    }
}
fn json(status: u16, value: &impl Serialize) -> Response { Response { status, body: serde_json::to_string(value).unwrap() } }
fn parse<'a, T: Deserialize<'a>>(body: &'a str) -> Result<T, HttpError> { serde_json::from_str(body).map_err(|_| HttpError(500, "internal".to_owned())) }
fn parse_query(text: &str) -> BTreeMap<String, String> {
    text.split('&').filter(|p| !p.is_empty()).map(|p| { let (k, v) = p.split_once('=').unwrap_or((p, "")); (k.to_owned(), percent_encoding::percent_decode_str(v).decode_utf8_lossy().into_owned()) }).collect()
}
fn handle(store: &mut Store, request: &Request) -> Response {
    route(store, request).unwrap_or_else(|HttpError(status, error)| json(status, &Problem { error: &error }))
}
fn route(store: &mut Store, request: &Request) -> Result<Response, HttpError> {
    let (path, query) = request.path.split_once('?').unwrap_or((&request.path, ""));
    let mut parts = path.split('/').filter(|part| !part.is_empty());
    if parts.next() != Some("tickets") { return Err(HttpError(404, "no such path".to_owned())); }
    let (id, rest) = (parts.next(), parts.next());
    Ok(match (request.method, id, rest) {
        ("POST", None, _) => {
            let input: NewTicket = parse(&request.body)?;
            if input.title.trim().is_empty() { return Err(HttpError(400, "title is empty".to_owned())); }
            if input.title.chars().count() > 120 { return Err(HttpError(400, "title is too long".to_owned())); }
            if input.tags.len() > 8 { return Err(HttpError(400, "too many tags".to_owned())); }
            json(201, store.create(input))
        }
        ("GET", None, _) => {
            let items: Vec<Summary> = store.search(&parse_query(query)).into_iter().map(|t| Summary { id: &t.id, title: &t.title, state: t.state, priority: t.priority, tags: &t.tags, comments: t.comments.len() }).collect();
            json(200, &Found { count: items.len(), items })
        }
        ("POST", Some(id), Some("comments")) => json(201, store.comment(id, parse(&request.body)?)?),
        ("GET", Some(id), _) => json(200, store.get(id)?),
        ("PATCH", Some(id), _) => json(200, store.patch(id, parse(&request.body)?)?),
        ("DELETE", Some(id), _) => { store.remove(id)?; Response { status: 204, body: String::new() } }
        (method, ..) => return Err(HttpError(405, format!("{method} not allowed"))),
    })
}

struct Random(u64);
impl Random { fn next(&mut self, limit: usize) -> usize { self.0 = self.0 * 48271 % 2147483647; self.0 as usize % limit } }
const WORDS: [&str; 10] = ["printer", "login", "invoice", "slow", "crash", "export", "mobile", "café", "search", "password"];
const PEOPLE: [&str; 4] = ["ada", "grace", "linus", "edsger"];
fn sentence(random: &mut Random, length: usize) -> String { let words: Vec<&str> = (0..length).map(|_| WORDS[random.next(10)]).collect(); words.join(" ") }
fn text(value: &impl Serialize) -> String { serde_json::to_string(value).unwrap() }
fn next_request(random: &mut Random, count: usize) -> Request {
    let id = 1 + random.next(count + 5);
    let one = |path: String| Request { method: "GET", path, body: String::new() };
    match random.next(20) {
        0..3 => { let title = sentence(random, 4); let body = sentence(random, 25); let tags = vec![WORDS[random.next(10)].to_owned(), "Web".to_owned()];
            Request { method: "POST", path: "/tickets".to_owned(), body: text(&NewTicket { title, body, priority: Priority::Normal, tags }) } }
        3..10 => one(format!("/tickets/T-{id}")),
        10 => one(format!("/tickets?state=open&tag={}&limit=10", WORDS[random.next(10)])),
        11..15 => Request { method: "PATCH", path: format!("/tickets/T-{id}"), body: text(&TicketPatch { state: Some(State::Doing), assignee: Some(PEOPLE[random.next(4)].to_owned()), priority: None }) },
        15..19 => { let author = PEOPLE[random.next(4)].to_owned(); Request { method: "POST", path: format!("/tickets/T-{id}/comments"), body: text(&NewComment { author, text: sentence(random, 8) }) } }
        _ => Request { method: "DELETE", path: format!("/tickets/T-{id}"), body: String::new() },
    }
}
fn main() {
    let mut store = Store { tickets: IndexMap::new(), next_id: 1, clock: 1_798_761_600_000 };
    let mut random = Random(7);
    let (mut statuses, mut bytes, mut created) = (BTreeMap::new(), 0, 0);
    for _ in 0..30000 {
        let request = next_request(&mut random, created);
        let response = handle(&mut store, &request);
        if response.status == 201 && request.path == "/tickets" { created += 1; }
        *statuses.entry(response.status).or_insert(0) += 1;
        bytes += response.body.encode_utf16().count();
    }
    println!("{}", statuses.iter().map(|(s, n)| format!("{s}:{n}")).collect::<Vec<_>>().join(" "));
    println!("{bytes} {} 30000", store.tickets.len());
    println!("{}", handle(&mut store, &Request { method: "GET", path: "/tickets?limit=2".to_owned(), body: String::new() }).body);
}
