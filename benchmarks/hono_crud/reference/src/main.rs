//! Single-threaded SQLite todo API for comparison with the shipped Hono app.
use axum::{
    Json, Router,
    body::Bytes,
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use chrono::{SecondsFormat, Utc};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex, MutexGuard};

#[global_allocator]
static ALLOCATOR: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Clone)]
struct Db(Arc<Mutex<Connection>>);

impl Db {
    fn lock(&self) -> Result<MutexGuard<'_, Connection>, ApiError> {
        self.0.lock().map_err(|_| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "database unavailable".into(),
            )
        })
    }
}

struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(error: rusqlite::Error) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, error.to_string())
    }
}

fn bad(message: &str) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.into())
}

fn missing() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "todo not found".into())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Todo {
    id: i64,
    title: String,
    done: bool,
    created_at: String,
}

impl Todo {
    fn read(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            title: row.get(1)?,
            done: row.get(2)?,
            created_at: row.get(3)?,
        })
    }

    fn find(db: &Connection, id: f64) -> Result<Self, ApiError> {
        db.prepare_cached("SELECT id, title, done, created_at FROM todos WHERE id = ?")?
            .query_row([id], Self::read)
            .optional()?
            .ok_or_else(missing)
    }
}

fn parse_id(raw: &str) -> Result<f64, ApiError> {
    raw.trim()
        .parse::<f64>()
        .ok()
        .filter(|n| *n > 0.0 && n.fract() == 0.0)
        .ok_or_else(|| bad("id must be a positive integer"))
}

struct Input {
    title: Option<String>,
    done: Option<bool>,
}

impl Input {
    fn parse(bytes: &[u8], creating: bool) -> Result<Self, ApiError> {
        let mut body: Value = serde_json::from_slice(bytes)
            .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
        if !body.is_object() && !body.is_array() {
            return Err(bad("body must be a JSON object"));
        }
        let title = match body.get_mut("title").map(Value::take) {
            Some(Value::String(s)) if !s.trim().is_empty() => Some(s),
            None if !creating => None,
            _ => return Err(bad("title must be a non-empty string")),
        };
        let done = body
            .get("done")
            .map(|v| v.as_bool().ok_or_else(|| bad("done must be a boolean")))
            .transpose()?;
        if title.is_none() && done.is_none() {
            return Err(bad("patch must set title or done"));
        }
        Ok(Self { title, done })
    }
}

async fn list(State(db): State<Db>) -> Result<Json<Vec<Todo>>, ApiError> {
    let conn = db.lock()?;
    let mut statement =
        conn.prepare_cached("SELECT id, title, done, created_at FROM todos ORDER BY id")?;
    let todos = statement
        .query_map([], Todo::read)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Json(todos))
}

async fn one(State(db): State<Db>, Path(raw): Path<String>) -> Result<Json<Todo>, ApiError> {
    let id = parse_id(&raw)?;
    let conn = db.lock()?;
    Ok(Json(Todo::find(&conn, id)?))
}

async fn create(State(db): State<Db>, body: Bytes) -> Result<(StatusCode, Json<Todo>), ApiError> {
    let input = Input::parse(&body, true)?;
    let title = input
        .title
        .ok_or_else(|| bad("title must be a non-empty string"))?;
    let done = input.done.unwrap_or(false);
    let created_at = Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true);
    let conn = db.lock()?;
    conn.prepare_cached("INSERT INTO todos (title, done, created_at) VALUES (?, ?, ?)")?
        .execute(params![title, done, created_at])?;
    Ok((
        StatusCode::CREATED,
        Json(Todo {
            id: conn.last_insert_rowid(),
            title,
            done,
            created_at,
        }),
    ))
}

async fn update(
    State(db): State<Db>,
    Path(raw): Path<String>,
    body: Bytes,
) -> Result<Json<Todo>, ApiError> {
    let id = parse_id(&raw)?;
    let patch = Input::parse(&body, false)?;
    let conn = db.lock()?;
    let mut todo = Todo::find(&conn, id)?;
    if let Some(title) = patch.title {
        todo.title = title;
    }
    if let Some(done) = patch.done {
        todo.done = done;
    }
    conn.prepare_cached("UPDATE todos SET title = ?, done = ? WHERE id = ?")?
        .execute(params![todo.title, todo.done, todo.id])?;
    Ok(Json(todo))
}

async fn remove(State(db): State<Db>, Path(raw): Path<String>) -> Result<StatusCode, ApiError> {
    let id = parse_id(&raw)?;
    if db
        .lock()?
        .prepare_cached("DELETE FROM todos WHERE id = ?")?
        .execute([id])?
        == 0
    {
        return Err(missing());
    }
    Ok(StatusCode::NO_CONTENT)
}

async fn not_found() -> ApiError {
    ApiError(StatusCode::NOT_FOUND, "route not found".into())
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let conn = Connection::open("todos.db")?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS todos (
        id INTEGER PRIMARY KEY AUTOINCREMENT, title TEXT NOT NULL,
        done INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL
    )",
    )?;
    let app = Router::new()
        .route("/todos", get(list).post(create))
        .route("/todos/:id", get(one).patch(update).delete(remove))
        .method_not_allowed_fallback(not_found)
        .fallback(not_found)
        .with_state(Db(Arc::new(Mutex::new(conn))));
    let port: u16 = std::env::var("PORT")
        .unwrap_or_else(|_| "3000".into())
        .parse()?;
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
