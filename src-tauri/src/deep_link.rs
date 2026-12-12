use std::{collections::VecDeque, sync::Mutex};
use serde::Serialize;
use tauri::{Emitter, Manager, Runtime};
use crate::external::{parse_uri, Action, Kind};

const MAX_PENDING: usize = 128;
const RESERVED_CONTROLS:usize=8;
const RESERVED_CONTROL_BYTES:usize=RESERVED_CONTROLS*128;
const MAX_QUEUED_BYTES: usize = 8 * 1024 * 1024;

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PendingAction { pub delivery_id: u64, pub action: Action, pub from_tray: bool }

#[derive(Default)]
struct Queue { entries: VecDeque<PendingAction>, controls:VecDeque<PendingAction>, next: u64, bytes: usize }

impl Queue {
    fn push(&mut self, action: Action) -> Result<(), String> { self.push_origin(action,false).map(|_|()) }
    fn push_origin(&mut self, action: Action, from_tray: bool) -> Result<u64, String> {
        let size = action.payload.as_ref().map_or(0, String::len);
        let control=matches!(action.kind,Kind::QueueReview|Kind::QueuePause|Kind::QueueResume|Kind::QueueCancel|Kind::QueueSkip);
        if self.entries.len()+self.controls.len()>=MAX_PENDING||
            (!control&&self.entries.len()>=MAX_PENDING-RESERVED_CONTROLS)||
            self.bytes.saturating_add(size)>if control{MAX_QUEUED_BYTES}else{MAX_QUEUED_BYTES-RESERVED_CONTROL_BYTES} {

            return Err("External command queue is full.".into());
        }
        self.next = self.next.checked_add(1).ok_or("External command sequence exhausted.")?;
        self.bytes += size;
        let entry=PendingAction { delivery_id: self.next, action, from_tray };
        if control{self.controls.push_back(entry);}else{self.entries.push_back(entry);}
        Ok(self.next)
    }
    // Only the just-admitted tail can be withdrawn, while the same queue
    // mutex excludes consumers and other producers.
    fn withdraw(&mut self,id:u64)->bool{
        let entry=if self.controls.back().is_some_and(|entry|entry.delivery_id==id){self.controls.pop_back()}
            else if self.entries.back().is_some_and(|entry|entry.delivery_id==id){self.entries.pop_back()}
            else{return false;};
        if let Some(entry)=entry{self.bytes-=entry.action.payload.as_ref().map_or(0,String::len);}
        true
    }
    fn peek(&self) -> Option<PendingAction> { self.controls.front().or_else(||self.entries.front()).cloned() }
    fn ack(&mut self, id: u64) -> bool {
        // A control can arrive after an ordinary request was dispatched.
        // Ack only the head of its own lane, without reordering either lane.
        let entry=if self.controls.front().is_some_and(|entry|entry.delivery_id==id){self.controls.pop_front()}
            else if self.entries.front().is_some_and(|entry|entry.delivery_id==id){self.entries.pop_front()}
            else{return false;};
        if let Some(entry)=entry{self.bytes-=entry.action.payload.as_ref().map_or(0,String::len);}
        true
    }
}

#[derive(Default)]
pub struct PendingDeepLinks(Mutex<Queue>);

#[tauri::command]
pub fn peek_pending_deep_link(pending: tauri::State<'_, PendingDeepLinks>,lane:Option<String>) -> Result<Option<PendingAction>, String> {
    let queue=pending.0.lock().map_err(|_| "External command queue unavailable.")?;
    match lane.as_deref(){
        None=>Ok(queue.peek()),
        Some("control")=>Ok(queue.controls.front().cloned()),
        Some("normal")=>Ok(queue.entries.front().cloned()),
        _=>Err("Unknown external command lane.".into()),
    }
}

#[tauri::command]
pub fn ack_pending_deep_link(pending: tauri::State<'_, PendingDeepLinks>, delivery_id: u64) -> Result<(), String> {
    if pending.0.lock().map_err(|_| "External command queue unavailable.")?.ack(delivery_id) { Ok(()) }
    else { Err("External command acknowledgment out of order.".into()) }
}

pub(crate) fn enqueue_tray_action<R:Runtime>(app:&tauri::AppHandle<R>,kind:Kind){
    let result=Action::new(kind,None).and_then(|action|{
        let pending=app.try_state::<PendingDeepLinks>().ok_or("External command queue unavailable.")?;
        let mut queue=pending.0.lock().map_err(|_|"External command queue unavailable.")?;
        queue.push_origin(action,true).map(|_|())
    });
    match result{
        Ok(())=>{let _=app.emit("deep-link://action",());},
        Err(error)=>{let _=app.emit("external-command-error",error);}
    }
}
pub fn handle_args<R:Runtime>(app:&tauri::AppHandle<R>,args:&[String]){
    if args.iter().any(|arg|arg=="--internal-cli-delivery"){
        let result=(||->Result<(),String>{
            if args.len()!=3||args[0]!="--internal-cli-delivery"{return Err("Invalid CLI receipt arguments.".into());}
            let config=app.path().app_config_dir().map_err(|_|"CLI delivery configuration unavailable.")?;
            let pending=app.try_state::<PendingDeepLinks>().ok_or("External command queue unavailable.")?;
            let mut queue=pending.0.lock().map_err(|_|"External command queue unavailable.")?;
            let uri=args[2].strip_prefix("receipt-").ok_or("Missing internal CLI payload envelope.")?;
            let claim=crate::cli_delivery::claim(&config,&args[1],uri)?;
            let result=parse_uri(uri).and_then(|action|queue.push_origin(action,false));
            let finished=crate::cli_delivery::finish(claim,result.is_ok());
            match result{
                Ok(id) if matches!(finished,Ok(true))=>{
                    drop(queue);let _=app.emit("deep-link://action",());Ok(())
                }
                Ok(id)=>{
                    if !queue.withdraw(id){return Err("CLI admission rollback failed.".into());}
                    finished?;
                    Err("CLI delivery expired before queue admission.".into())
                }
                Err(error)=>{finished?;Err(error)}
            }
        })();
        if let Err(error)=result{let _=app.emit("external-command-error",error);}
        return;
    }
    handle_urls(app,args);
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
    fn controls_bypass_blocked_normal_requests_but_preserve_lane_order(){
        let mut q=Queue::default();
        q.push(Action::new(Kind::Open,None).unwrap()).unwrap();
        let in_flight=q.peek().unwrap().delivery_id;
        q.push(Action::new(Kind::Add,None).unwrap()).unwrap();
        q.push(Action::new(Kind::QueueResume,None).unwrap()).unwrap();
        q.push(Action::new(Kind::QueueCancel,None).unwrap()).unwrap();
        assert_eq!(q.peek().unwrap().action.kind,Kind::QueueResume);
        assert!(!q.ack(in_flight+3));
        assert!(q.ack(in_flight)); // ordinary operation already in flight
        assert_eq!(q.peek().unwrap().delivery_id,in_flight+2);
        assert!(q.ack(in_flight+2));
        assert_eq!(q.peek().unwrap().action.kind,Kind::QueueCancel);
        assert!(q.ack(in_flight+3));
        assert_eq!(q.peek().unwrap().action.kind,Kind::Add);
    }
    #[test]
    fn failed_receipt_withdraws_only_new_tail_without_reordering_lanes(){
        let mut q=Queue::default();
        q.push(Action::new(Kind::Open,None).unwrap()).unwrap();
        let first=q.peek().unwrap().delivery_id;
        let action=Action::new(Kind::Add,Some("https://github.com/a/b".into())).unwrap();
        let failed=q.push_origin(action,false).unwrap();
        let control=q.push_origin(Action::new(Kind::QueuePause,None).unwrap(),false).unwrap();
        assert!(!q.withdraw(first));assert!(q.withdraw(failed));assert!(!q.withdraw(failed));
        assert_eq!(q.bytes,0);assert_eq!(q.peek().unwrap().delivery_id,control);
        assert!(q.ack(control));assert!(q.ack(first));assert!(q.peek().is_none());
        let next=q.push_origin(Action::new(Kind::Open,None).unwrap(),false).unwrap();assert!(next>control);
    }
    #[test]
    fn queue_bounded_and_recovers_capacity() {
        let mut q = Queue::default();
        for _ in 0..MAX_PENDING-RESERVED_CONTROLS { q.push(Action::new(Kind::Open,None).unwrap()).unwrap(); }
        assert!(q.push(Action::new(Kind::Open,None).unwrap()).is_err());
        for _ in 0..RESERVED_CONTROLS{q.push(Action::new(Kind::QueueResume,None).unwrap()).unwrap();}
        assert!(q.push(Action::new(Kind::QueueResume,None).unwrap()).is_err());
        let id=q.peek().unwrap().delivery_id;assert!(q.ack(id));
        assert!(q.push(Action::new(Kind::QueueResume,None).unwrap()).is_ok());
    }
}
