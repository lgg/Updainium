//! Final GUI exit and mutation admission share one atomic state.
use std::sync::{Arc,atomic::{AtomicUsize,Ordering}};

const CLOSED:usize=usize::MAX;
#[derive(Default)]
pub(crate) struct MutationGate(Arc<AtomicUsize>);
pub(crate) struct MutationLease(Arc<AtomicUsize>);

impl MutationGate{
    pub(crate) fn admit(&self)->Result<MutationLease,String>{
        self.0.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|{
            if n>=CLOSED-1{None}else{Some(n+1)}
        }).map_err(|_|"Application shutdown is in progress.".to_owned())?;
        Ok(MutationLease(self.0.clone()))
    }
    pub(crate) fn close_if_idle(&self)->bool{
        self.0.compare_exchange(0,CLOSED,Ordering::AcqRel,Ordering::Acquire).is_ok()
    }
    pub(crate) fn reopen(&self){
        let _=self.0.compare_exchange(CLOSED,0,Ordering::AcqRel,Ordering::Acquire);
    }
}
impl Drop for MutationLease{
    fn drop(&mut self){self.0.fetch_sub(1,Ordering::AcqRel);}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn leases_block_final_exit_and_closed_gate_denies_new_mutations(){
        let gate=MutationGate::default();
        let first=gate.admit().unwrap();let second=gate.admit().unwrap();
        assert!(!gate.close_if_idle());drop(first);assert!(!gate.close_if_idle());
        drop(second);assert!(gate.close_if_idle());assert!(gate.admit().is_err());
        gate.reopen();assert!(gate.admit().is_ok());
    }
    #[test]fn concurrent_admission_and_exit_never_both_succeed(){
        use std::sync::Barrier;
        for _ in 0..64{
            let gate=Arc::new(MutationGate::default());let start=Arc::new(Barrier::new(2));
            let finish=Arc::new(Barrier::new(2));
            let worker={let gate=gate.clone();let start=start.clone();let finish=finish.clone();
                std::thread::spawn(move||{start.wait();let lease=gate.admit();finish.wait();lease.is_ok()})};
            start.wait();let closed=gate.close_if_idle();finish.wait();
            assert_ne!(closed,worker.join().unwrap());
        }
    }
}
