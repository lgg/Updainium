//! Cancellation tombstones are checked under the same admission lock as active
//! requests. Saturation fails closed rather than evicting an unexpired cancel.
use std::{collections::HashMap,sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};
const TTL:Duration=Duration::from_secs(60);
const CAPACITY:usize=256;
pub(crate) fn valid_id(id:&str)->bool{!id.is_empty()&&id.len()<=100&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')}
#[derive(Default)]
pub(crate) struct EarlyCancellation{ids:HashMap<String,Instant>,blocked_until:Option<Instant>}
impl EarlyCancellation{
    fn prune(&mut self,now:Instant){
        self.ids.retain(|_,expiry|*expiry>now);
        if self.blocked_until.is_some_and(|expiry|expiry<=now){self.blocked_until=None;}
    }
    pub(crate) fn check(&mut self,id:&str)->Result<(),String>{
        if !valid_id(id){return Err("Invalid request identifier.".into());}
        let now=Instant::now();self.prune(now);
        if self.ids.contains_key(id)||self.blocked_until.is_some(){return Err("Request cancelled or cancellation registry temporarily saturated.".into());}
        Ok(())
    }
    pub(crate) fn remember(&mut self,id:&str)->Result<(),String>{
        if !valid_id(id){return Err("Invalid request identifier.".into());}
        let now=Instant::now();self.prune(now);
        if self.ids.contains_key(id)||self.ids.len()<CAPACITY{self.ids.insert(id.to_owned(),now+TTL);}
        else{self.blocked_until=Some(now+TTL);}
        Ok(())
    }
}
#[derive(Default)]
struct State{active:Option<(Option<String>,Arc<AtomicBool>)>,early:EarlyCancellation}
#[derive(Default)]
pub(crate) struct SingleRequestRegistry(Mutex<State>);
pub(crate) struct RequestLease<'a>{registry:&'a SingleRequestRegistry,pub(crate) flag:Arc<AtomicBool>}
/// Read-only IPC waiters may disappear while a blocking worker still owns its
/// lease. Signal cancellation on waiter drop without releasing worker ownership.
pub(crate) struct CancelOnDrop(pub(crate) Arc<AtomicBool>);
impl Drop for CancelOnDrop{
    fn drop(&mut self){self.0.store(true,Ordering::Release);}
}
impl Drop for RequestLease<'_>{
    fn drop(&mut self){
        if let Ok(mut state)=self.registry.0.lock(){
            if state.active.as_ref().is_some_and(|(_,flag)|Arc::ptr_eq(flag,&self.flag)){state.active=None;}
        }
    }
}
impl SingleRequestRegistry{
    pub(crate) fn start(&self,id:String)->Result<RequestLease<'_>,String>{self.admit(Some(id))}
    pub(crate) fn start_internal(&self)->Result<RequestLease<'_>,String>{self.admit(None)}
    pub(crate) fn internal_active(&self)->bool{
        self.0.try_lock().map_or(true,|state|state.active.as_ref().is_some_and(|(id,_)|id.is_none()))
    }
    fn admit(&self,id:Option<String>)->Result<RequestLease<'_>,String>{
        let mut state=self.0.lock().map_err(|_|"Request registry unavailable.")?;
        if let Some(id)=&id{state.early.check(id)?;}
        if state.active.is_some(){return Err("Another operation is active.".into());}
        let flag=Arc::new(AtomicBool::new(false));
        state.active=Some((id,flag.clone()));
        Ok(RequestLease{registry:self,flag})
    }
    pub(crate) fn cancel(&self,id:&str)->Result<bool,String>{
        let mut state=self.0.lock().map_err(|_|"Request registry unavailable.")?;
        state.early.remember(id)?;
        if let Some((Some(active),flag))=&state.active{if active==id{flag.store(true,Ordering::Release);}}
        Ok(true)
    }
}
/// A separate read-only blocking-worker lane. Admission is non-queuing and
/// the owned permit stays with the actual worker, not with the IPC waiter.
pub(crate) struct BlockingWorkerBudget{
    slots:Arc<tokio::sync::Semaphore>,
}
impl BlockingWorkerBudget{
    pub(crate) fn new(capacity:usize)->Self{Self{slots:Arc::new(tokio::sync::Semaphore::new(capacity))}}
    fn admit(&self)->Result<tokio::sync::OwnedSemaphorePermit,String>{
        self.slots.clone().try_acquire_owned().map_err(|_|"Native observation workers are busy; retry after they settle.".into())
    }
    pub(crate) async fn run<T:Send+'static>(
        &self,budget:Duration,work:impl FnOnce()->Result<T,String>+Send+'static,
    )->Result<T,String>{
        let started=Instant::now();
        let permit=self.admit()?;
        let worker=tauri::async_runtime::spawn_blocking(move||{
            let _permit=permit;
            if started.elapsed()>=budget{return Err("Native observation expired before execution.".into());}
            work()
        });
        tokio::time::timeout(budget.saturating_sub(started.elapsed()),worker).await
            .map_err(|_|"Native observation timed out; result is unknown.".to_owned())?
            .map_err(|_|"Native observation worker failed.".to_owned())?
    }
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn cancellation_before_registration_and_internal_isolation(){
        let registry=SingleRequestRegistry::default();
        assert!(registry.cancel("early").unwrap());
        assert!(registry.start("early".into()).is_err());
        assert!(registry.cancel("early").unwrap());
        let active=registry.start("current".into()).unwrap();
        registry.cancel("other").unwrap();
        assert!(!active.flag.load(Ordering::Acquire));
        registry.cancel("current").unwrap();
        assert!(active.flag.load(Ordering::Acquire));drop(active);
        assert!(registry.start("current".into()).is_err());
        assert!(!registry.internal_active());
        let internal=registry.start_internal().unwrap();
        assert!(registry.internal_active());
        registry.cancel("mutation").unwrap();
        assert!(!internal.flag.load(Ordering::Acquire));
        drop(internal);assert!(!registry.internal_active());
    }
    #[test]fn dropped_waiter_cancels_but_does_not_release_worker_ownership(){
        let registry=SingleRequestRegistry::default();
        let lease=registry.start("first".into()).unwrap();
        let waiter=CancelOnDrop(lease.flag.clone());
        drop(waiter);
        assert!(lease.flag.load(Ordering::Acquire));
        assert!(registry.start("second".into()).is_err());
        drop(lease);
        assert!(registry.start("second".into()).is_ok());
    }
    #[test]fn blocking_worker_capacity_is_owned_by_actual_workers(){
        let budget=BlockingWorkerBudget::new(4);
        let (ready_tx,ready_rx)=std::sync::mpsc::channel();
        let mut releases=Vec::new();let mut workers=Vec::new();
        for _ in 0..4{
            let permit=budget.admit().unwrap();
            let ready=ready_tx.clone();
            let (release_tx,release_rx)=std::sync::mpsc::channel();
            releases.push(release_tx);
            workers.push(std::thread::spawn(move||{
                let _permit=permit;
                ready.send(()).unwrap();
                release_rx.recv().unwrap();
            }));
        }
        for _ in 0..4{ready_rx.recv_timeout(Duration::from_secs(2)).unwrap();}
        // No waiting IPC handle owns these permits; a fifth source must fail
        // admission even if all four logical observations have timed out.
        for _ in 0..8{assert!(budget.admit().is_err());}
        releases.remove(0).send(()).unwrap();
        workers.remove(0).join().unwrap();
        let replacement=budget.admit().unwrap();
        assert!(budget.admit().is_err());drop(replacement);
        for release in releases{release.send(()).unwrap();}
        for worker in workers{worker.join().unwrap();}
        assert_eq!(budget.slots.available_permits(),4);
    }
    #[test]fn capacity_does_not_evict_unexpired_cancel(){
        let mut early=EarlyCancellation::default();
        for i in 0..=CAPACITY{early.remember(&format!("request-{i}")).unwrap();}
        assert_eq!(early.ids.len(),CAPACITY);
        assert!(early.check("request-0").is_err());
        assert!(early.check("request-256").is_err());
        assert!(early.check("unrelated").is_err());
        early.prune(Instant::now()+TTL+Duration::from_secs(1));
        assert!(early.check("unrelated").is_ok());
    }
}
