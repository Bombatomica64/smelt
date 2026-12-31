//! Python HTTP requests and readable responses.
use super::PyLibraryKind::{Constructor, Function, Method, Property};
use super::PyLibraryRow;

/// Operations on a request or its response.
pub(super) const ROWS: &[PyLibraryRow] = &[
    PyLibraryRow::new(Property, "http.client.HTTPResponse.headers", "(self) -> HTTPMessage", "SmeltPyHTTPResponse::headers").never_raises().only_answers(),
    PyLibraryRow::new(Method, "http.client.HTTPMessage.get", "(self, name: str, failobj: str | None = None) -> str | None", "SmeltPyHTTPMessage::get").never_raises().only_answers(),
    PyLibraryRow::new(Property, "urllib.error.URLError.reason", "(self) -> str", "SmeltPyUrlError::reason").only_answers(),
    PyLibraryRow::new(Property, "urllib.error.HTTPError.code", "(self) -> int", "SmeltPyHTTPResponse::error_code").only_answers(),
    PyLibraryRow::new(Property, "urllib.error.HTTPError.headers", "(self) -> HTTPMessage", "SmeltPyHTTPResponse::error_headers").only_answers(),
    PyLibraryRow::new(Method, "urllib.error.HTTPError.read", "(self, amt: int | None = None) -> bytes", "SmeltPyHTTPResponse::error_read").calls_nothing(),
    PyLibraryRow::new(Constructor, "urllib.request.Request", "(url: str, data: bytes | None = None, headers: dict[str, str] = {}, *, method: str | None = None) -> Request", "SmeltPyRequest::new").calls_nothing(),
    PyLibraryRow::new(Method, "urllib.request.Request.get_method", "(self) -> str", "SmeltPyRequest::method").never_raises().only_answers(),
    PyLibraryRow::new(Method, "urllib.request.Request.get_full_url", "(self) -> str", "SmeltPyRequest::url").never_raises().only_answers(),
    PyLibraryRow::new(Method, "urllib.request.Request.get_header", "(self, header_name: str, default: str | None = None) -> str | None", "SmeltPyRequest::header").never_raises().only_answers(),
    PyLibraryRow::new(Function, "urllib.request.urlopen", "(url: Request, data: bytes | None = None) -> HTTPResponse", "SmeltPyRequest::open").calls_nothing(),
    PyLibraryRow::new(Function, "urllib.request.urlopen", "(url: Request, data: bytes | None = None, *, timeout: float) -> HTTPResponse", "SmeltPyRequest::timed").calls_nothing(),
    PyLibraryRow::new(Method, "http.client.HTTPResponse.__enter__", "(self, /) -> HTTPResponse", "SmeltPyHTTPResponse::enter").calls_nothing(),
    PyLibraryRow::new(Method, "http.client.HTTPResponse.__exit__", "(self, /, *exc_info: Unused) -> None", "SmeltPyHTTPResponse::close").calls_nothing().never_raises(),
    PyLibraryRow::new(Method, "http.client.HTTPResponse.close", "(self, /) -> None", "SmeltPyHTTPResponse::close").calls_nothing().never_raises(),
    PyLibraryRow::new(Method, "http.client.HTTPResponse.read", "(self, amt: int | None = None) -> bytes", "SmeltPyHTTPResponse::read").calls_nothing(),
    PyLibraryRow::new(Method, "http.client.HTTPResponse.getheader", "(self, name: str, default: str | None = None) -> str | None", "SmeltPyHTTPResponse::header").never_raises().only_answers(),
    PyLibraryRow::new(Method, "http.client.HTTPResponse.getcode", "(self) -> int", "SmeltPyHTTPResponse::status").never_raises().only_answers(),
    PyLibraryRow::new(Property, "http.client.HTTPResponse.status", "(self) -> int", "SmeltPyHTTPResponse::status").never_raises().only_answers(),
];
