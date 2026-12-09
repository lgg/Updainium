use std::{collections::VecDeque, sync::Mutex};
use serde::Serialize;
use tauri::{Emitter, Manager, Runtime};
use crate::external::{parse_uri, Action};

const MAX_PENDING: usize = 128;
const MAX_QUEUED_BYTES: usize = 8 * 1024 * 1024;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PendingAction { pub delivery_id: u64, pub action: Action }

#[derive(Default)]
struct Queue { entries: VecDeque<PendingAction>, next: u64, bytes: usize }

impl Queue {
    fn push(&mut self, action: Action) -> Result<(), String> {
        let size = action.payload.as_ref().map_or(0, String::len);
        if self.entries.len() >= MAX_PENDING || self.bytes.saturating_add(size) > MAX_QUEUED_BYTES {
            return Err("External command queue is full.".into());
        }
        self.next = self.next.checked_add(1).ok_or("External command sequence exhausted.")?;
        self.bytes += size;
        self.entries.push_back(PendingAction { delivery_id: self.next, action });
        Ok(())
    }
    fn peek(&self) -> Option<PendingAction> { self.entries.front().cloned() }
    fn ack(&mut self, id: u64) -> bool {
        if self.entries.front().is_none_or(|entry| entry.delivery_id != id) { return false; }
        if let Some(entry) = self.entries.pop_front() {
            self.bytes -= entry.action.payload.as_ref().map_or(0, String::len);
        }
        true
    }
}

#[derive(Default)]
pub struct PendingDeepLinks(Mutex<Queue>);

#[tauri::command]
pub fn peek_pending_deep_link(pending: tauri::State<'_, PendingDeepLinks>) -> Result<Option<PendingAction>, String> {
    Ok(pending.0.lock().map_err(|_| "External command queue unavailable.")?.peek())
}

#[tauri::command]
pub fn ack_pending_deep_link(pending: tauri::State<'_, PendingDeepLinks>, delivery_id: u64) -> Result<(), String> {
    if pending.0.lock().map_err(|_| "External command queue unavailable.")?.ack(delivery_id) { Ok(()) }
    else { Err("External command acknowledgment out of order.".into()) }
}

pub fn handle_urls<R: Runtime>(app: &tauri::AppHandle<R>, urls: &[String]) {
    let Some(pending) = app.try_state::<PendingDeepLinks>() else { return };
    for url in urls {
        if !url.starts_with("updainium:") { continue; }
        let result = parse_uri(url).and_then(|action| {
            pending.0.lock().map_err(|_| "External command queue unavailable.".to_owned())?.push(action)
        });
        if let Err(error) = result {
            eprintln!("External command rejected: {error}");
            let _ = app.emit("external-command-error", error);
        } else {
            // The event only wakes the UI; the queue remains the source of truth until ack.
            let _ = app.emit("deep-link://action", ());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::external::Kind;
    #[test]
    fn queue_peek_ack_is_ordered_and_repeated_commands_are_distinct() {
        let mut q = Queue::default();
        let action = Action::new(Kind::Open, None).unwrap();
        q.push(action.clone()).unwrap();
        q.push(action).unwrap();
        let a = q.peek().unwrap();
        assert_eq!(q.peek().unwrap().delivery_id, a.delivery_id);
        assert!(!q.ack(a.delivery_id + 1));
        assert!(q.ack(a.delivery_id));
        let b = q.peek().unwrap();
        assert_ne!(a.delivery_id, b.delivery_id);
        assert!(q.ack(b.delivery_id));
        assert!(q.peek().is_none());
    }
    #[test]
    fn queue_bounded_and_recovers_capacity() {
        let mut q = Queue::default();
        for _ in 0..MAX_PENDING { q.push(Action::new(Kind::Open,None).unwrap()).unwrap(); }
        assert!(q.push(Action::new(Kind::Open,None).unwrap()).is_err());
        let id = q.peek().unwrap().delivery_id;
        assert!(q.ack(id));
        assert!(q.push(Action::new(Kind::Open,None).unwrap()).is_ok());
    }
}
