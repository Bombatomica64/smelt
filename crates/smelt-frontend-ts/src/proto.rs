//! PROTOTYPE: instantiate an implementation at each call's resolved signature.
#![allow(missing_docs, clippy::all, clippy::pedantic, clippy::restriction)]
use smelt_hir::{ItemId, Symbol, TypeId};
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

pub type Decl = (u32, u32);
pub type Sig = (Vec<TypeId>, TypeId);
#[derive(Default)]
pub struct State {
    pub pass: u8,
    pub requests: BTreeMap<Decl, Vec<Sig>>,
    pub bodies: HashMap<(Decl, Sig), Result<ItemId, String>>,
    pub log: Vec<String>,
    pub lowered: usize,
}
pub static STATE: Mutex<Option<State>> = Mutex::new(None);
pub fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.lock().ok()?.as_mut().map(f)
}
pub fn decl(file: u32, name: Symbol) -> Decl { (file, name.0) }
