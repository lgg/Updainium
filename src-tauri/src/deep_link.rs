use std::{collections::{VecDeque,HashSet},sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}}};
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
struct Queue { entries: VecDeque<PendingAction>, controls:VecDeque<PendingAction>, next: u64, bytes: usize, reserved:HashSet<u64> }

fn is_control(kind:&Kind)->bool{matches!(kind,Kind::QueueReview|Kind::QueuePause|Kind::QueueResume|Kind::QueueCancel|Kind::QueueSkip)}

impl Queue {
    fn push(&mut self, action: Action) -> Result<(), String> { self.push_origin(action,false).map(|_|()) }
    fn push_origin(&mut self, action: Action, from_tray: bool) -> Result<u64, String> {
        let size = action.payload.as_ref().map_or(0, String::len);
        let control=is_control(&action.kind);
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
    fn reserve(&mut self,action:Action)->Result<u64,String>{
        let id=self.push_origin(action,false)?;self.reserved.insert(id);Ok(id)
    }
    fn publish(&mut self,id:u64)->bool{self.reserved.remove(&id)}
    // A reserved entry counts toward capacity but is invisible until the
    // receipt worker commits it. Remove only that exact reservation.
    fn withdraw(&mut self,id:u64)->bool{
        if !self.reserved.remove(&id){return false;}
        let entry=if let Some(index)=self.controls.iter().position(|entry|entry.delivery_id==id){self.controls.remove(index)}
            else if let Some(index)=self.entries.iter().position(|entry|entry.delivery_id==id){self.entries.remove(index)}else{return false;};
        if let Some(entry)=entry{self.bytes-=entry.action.payload.as_ref().map_or(0,String::len);}
        true
    }
    fn head(&self,lane:&VecDeque<PendingAction>)->Option<PendingAction>{
        lane.front().filter(|entry|!self.reserved.contains(&entry.delivery_id)).cloned()
    }
    fn peek(&self) -> Option<PendingAction> { self.head(&self.controls).or_else(||self.head(&self.entries)) }
    fn ack(&mut self, id: u64) -> bool {
        if self.reserved.contains(&id){return false;}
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
pub struct PendingDeepLinks(Arc<Mutex<Queue>>,Arc<AtomicBool>,Arc<AtomicBool>);

struct ReceiptSlot(Arc<AtomicBool>);
impl ReceiptSlot{
    fn acquire(slot:&Arc<AtomicBool>)->Result<Self,String>{
        slot.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).map_err(|_|"CLI receipt worker is busy; retry.".to_owned())?;Ok(Self(slot.clone()))
    }
}
impl Drop for ReceiptSlot{fn drop(&mut self){self.0.store(false,Ordering::Release);}}
struct Reservation{queue:Arc<Mutex<Queue>>,id:u64,published:bool}
impl Reservation{
    fn publish(mut self)->Result<(),String>{
        if !self.queue.lock().map_err(|_|"External command queue unavailable.")?.publish(self.id){return Err("CLI admission reservation lost.".into());}
        self.published=true;Ok(())
    }
}
impl Drop for Reservation{fn drop(&mut self){if !self.published{if let Ok(mut queue)=self.queue.lock(){queue.withdraw(self.id);}}}}

#[tauri::command]
pub fn peek_pending_deep_link(pending: tauri::State<'_, PendingDeepLinks>,lane:Option<String>) -> Result<Option<PendingAction>, String> {
    let queue=pending.0.lock().map_err(|_| "External command queue unavailable.")?;
    match lane.as_deref(){
        None=>Ok(queue.peek()),
        Some("control")=>Ok(queue.head(&queue.controls)),
        Some("normal")=>Ok(queue.head(&queue.entries)),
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
            let uri=args[2].strip_prefix("receipt-").ok_or("Missing internal CLI payload envelope.")?;
            let action=parse_uri(uri)?;
            let pending=app.try_state::<PendingDeepLinks>().ok_or("External command queue unavailable.")?;
            // One bounded owned receipt worker per lane. No filesystem I/O
            // under the queue lock or in the lifecycle callback.
            let slot=ReceiptSlot::acquire(if is_control(&action.kind){&pending.2}else{&pending.1})?;
            let admission=crate::admit_gui_mutation(app)?;
            let id=pending.0.lock().map_err(|_|"External command queue unavailable.")?.reserve(action)?;
            let reservation=Reservation{queue:pending.0.clone(),id,published:false};
            let app=app.clone();let receipt_id=args[1].clone();let uri=uri.to_owned();
            tauri::async_runtime::spawn_blocking(move||{
                let _slot=slot;let _admission=admission;
                let result=(||->Result<(),String>{
                    let config=app.path().app_config_dir().map_err(|_|"CLI delivery configuration unavailable.")?;
                    let claim=crate::cli_delivery::claim(&config,&receipt_id,&uri)?;
                    if !crate::cli_delivery::finish(claim,true)?{return Err("CLI delivery expired before queue admission.".into());}
                    reservation.publish()?;
                    let _=app.emit("deep-link://action",());Ok(())
                })();
                if let Err(error)=result{
                    let _=app.emit("external-command-error",error);
                    // Rollback may uncover a later ready action in this lane.
                    let _=app.emit("deep-link://action",());
                }
            });
            Ok(())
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
        let failed=q.reserve(action).unwrap();
        let control=q.push_origin(Action::new(Kind::QueuePause,None).unwrap(),false).unwrap();
        assert!(!q.ack(failed));assert!(!q.withdraw(first));assert!(q.withdraw(failed));assert!(!q.withdraw(failed));
        assert_eq!(q.bytes,0);assert_eq!(q.peek().unwrap().delivery_id,control);
        assert!(q.ack(control));assert!(q.ack(first));assert!(q.peek().is_none());
        let next=q.push_origin(Action::new(Kind::Open,None).unwrap(),false).unwrap();assert!(next>control);
    }
    #[test]
    fn pending_receipt_is_invisible_and_other_lane_can_progress(){
        let mut q=Queue::default();
        let pending=q.reserve(Action::new(Kind::Open,None).unwrap()).unwrap();
        let later=q.push_origin(Action::new(Kind::Add,None).unwrap(),false).unwrap();
        assert!(q.peek().is_none());assert!(!q.ack(pending));assert!(!q.ack(later));
        let control=q.push_origin(Action::new(Kind::QueuePause,None).unwrap(),true).unwrap();
        assert_eq!(q.peek().unwrap().delivery_id,control);assert!(q.ack(control));
        assert!(q.peek().is_none());assert!(q.publish(pending));
        assert_eq!(q.peek().unwrap().delivery_id,pending);assert!(q.ack(pending));
        assert_eq!(q.peek().unwrap().delivery_id,later);
        let slot=Arc::new(AtomicBool::new(false));let lease=ReceiptSlot::acquire(&slot).unwrap();
        assert!(ReceiptSlot::acquire(&slot).is_err());drop(lease);assert!(ReceiptSlot::acquire(&slot).is_ok());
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
