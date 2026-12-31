//! Optional synchronous overlay clearance before a desktop action is dispatched.
use std::sync::OnceLock;

type Clearance = fn((i32, i32, i32, i32)) -> bool;
static CLEARANCE: OnceLock<Clearance> = OnceLock::new();

pub fn register(handler: Clearance) { let _ = CLEARANCE.set(handler); }

/// Also runs when cursor animation is off. Headless/CLI runs have no overlay to move.
pub fn clear_target(bounds: (i32, i32, i32, i32)) -> bool {
    CLEARANCE.get().is_none_or(|handler| handler(bounds))
}
