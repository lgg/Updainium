//! Weekly wall-clock slot and persisted claim contract, shared by GUI and CLI.
use chrono::{DateTime,Datelike,Days,Local,LocalResult,NaiveDate,NaiveDateTime,TimeZone};
use serde::{Deserialize,Serialize};
use serde_json::Value;
use std::collections::HashSet;
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Run{pub id:String,pub at:u64,pub outcome:String}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Job{
    pub id:String,pub source_id:String,pub url:String,pub enabled:bool,pub weekday:u32,pub hour:u32,pub minute:u32,
    pub missed:String,pub install:bool,pub created_at:u64,
    #[serde(default,skip_serializing_if="Option::is_none")]pub last_slot:Option<u64>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub last_slot_day:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]pub last_run:Option<Run>,
}
fn token(v:&str)->bool{crate::external::valid_id(v)}
fn timestamp(v:u64)->bool{v>0&&v<=8_640_000_000_000_000}
fn valid_day(value:&str,weekday:u32)->bool{
    value.len()==10&&NaiveDate::parse_from_str(value,"%Y-%m-%d").is_ok_and(|day|day.format("%Y-%m-%d").to_string()==value&&day.weekday().num_days_from_sunday()==weekday)
}
pub(crate) fn jobs(raw:&Value)->Result<Vec<Job>,String>{
    if raw.is_null(){return Ok(vec![]);}
    let entries=raw.as_array().filter(|a|a.len()<=100).ok_or("Invalid weekly jobs.")?;
    let mut ids=HashSet::new();let mut sources=HashSet::new();let mut jobs=Vec::new();
    for row in entries{
        let job:Job=serde_json::from_value(row.clone()).map_err(|_|"Invalid weekly job.")?;
        if row.get("lastSlot").is_some_and(Value::is_null)||row.get("lastSlotDay").is_some_and(Value::is_null)||row.get("lastRun").is_some_and(Value::is_null)||!token(&job.id)||!token(&job.source_id)||job.url.trim().is_empty()||job.url.trim()!=job.url||job.url.len()>2048||job.url.chars().any(char::is_control)||
            job.weekday>6||job.hour>23||job.minute>59||!matches!(job.missed.as_str(),"skip"|"within-day")||!timestamp(job.created_at)||
            job.last_slot.is_some_and(|v|!timestamp(v))||job.last_slot_day.as_deref().is_some_and(|v|job.last_slot.is_none()||!valid_day(v,job.weekday))||job.last_run.as_ref().is_some_and(|v|!token(&v.id)||!timestamp(v.at)||!matches!(v.outcome.as_str(),"running"|"completed"|"partial"|"review-required"|"cancelled"|"interrupted"))||
            !ids.insert(job.id.clone())||!sources.insert(job.source_id.clone()){return Err("Invalid or ambiguous weekly jobs.".into());}
        jobs.push(job);
    }Ok(jobs)
}
fn local_time(naive:NaiveDateTime)->Option<DateTime<Local>>{
    match Local.from_local_datetime(&naive){
        LocalResult::Single(v)=>Some(v),
        LocalResult::Ambiguous(a,b)=>Some(a.min(b)),
        LocalResult::None=>{
            // JS Date's compatible disambiguation: shift a nonexistent wall time by the gap.
            let before=(1..=180).find_map(|m|Local.from_local_datetime(&(naive-chrono::Duration::minutes(m))).latest())?;
            let after=(1..=180).find_map(|m|Local.from_local_datetime(&(naive+chrono::Duration::minutes(m))).earliest())?;
            let gap=after.offset().local_minus_utc()-before.offset().local_minus_utc();
            if gap<=0{return None;}
            Local.from_local_datetime(&(naive+chrono::Duration::seconds(i64::from(gap)))).earliest()
        }
    }
}
fn grace_ms(job:&Job)->u64{if job.missed=="within-day"{86_400_000}else{300_000}}
fn already_claimed(job:&Job,at:u64,day:&str)->bool{
    job.last_slot.is_some_and(|v|at<=v)||job.last_slot_day.as_deref().is_some_and(|v|day<=v)
}
fn due_slot(job:&Job,now:u64)->Option<(u64,String)>{
    if !timestamp(now)||!job.enabled||job.weekday>6||job.hour>23||job.minute>59||job.last_run.as_ref().is_some_and(|r|r.outcome=="running"||now<r.at){return None;}
    let current=Local.timestamp_millis_opt(i64::try_from(now).ok()?).single()?;
    let delta=(current.weekday().num_days_from_sunday()+7-job.weekday)%7;
    let mut date=current.date_naive().checked_sub_days(Days::new(u64::from(delta)))?;
    let mut at=local_time(date.and_hms_opt(job.hour,job.minute,0)?)?;
    if at>current{date=date.checked_sub_days(Days::new(7))?;at=local_time(date.and_hms_opt(job.hour,job.minute,0)?)?;}
    let at=u64::try_from(at.timestamp_millis()).ok()?;
    let day=date.format("%Y-%m-%d").to_string();
    if !valid_day(&day,job.weekday)||at<job.created_at||already_claimed(job,at,&day)||now.checked_sub(at)?>=grace_ms(job){return None;}
    Some((at,day))
}
pub(crate) fn due(job:&Job,now:u64)->Option<u64>{due_slot(job,now).map(|v|v.0)}
pub(crate) fn next_due_index(jobs:&[Job],now:u64)->Option<usize>{
    jobs.iter().enumerate().filter_map(|(index,job)|{
        let slot=due(job,now)?;
        Some((index,slot.saturating_add(grace_ms(job)),slot,job.id.as_str()))
    }).min_by(|a,b|(a.1,a.2,a.3).cmp(&(b.1,b.2,b.3))).map(|row|row.0)
}
pub(crate) fn recover(jobs:&mut [Job]){
    for job in jobs{if let Some(run)=job.last_run.as_mut(){if run.outcome=="running"{run.outcome="interrupted".into();}}}
}
pub(crate) fn claim(job:&mut Job,run_id:&str,now:u64,manual:bool)->bool{
    if !job.enabled||!token(run_id)||!timestamp(now)||now<job.created_at||job.last_run.as_ref().is_some_and(|r|r.outcome=="running"||r.id==run_id||now<r.at){return false;}
    let slot=due_slot(job,now);
    if !manual&&slot.is_none(){return false;}
    if let Some((at,day))=slot{job.last_slot=Some(at);job.last_slot_day=Some(day);}
    job.last_run=Some(Run{id:run_id.into(),at:now,outcome:"running".into()});true
}
#[derive(Serialize)]pub(crate) struct Plan{jobs:Vec<Job>,job:Option<Job>}
#[tauri::command]
pub(crate) fn plan_weekly_job(raw:Value,id:String,run_id:String,now:u64,manual:bool)->Result<Plan,String>{
    let mut jobs=jobs(&raw)?;recover(&mut jobs);
    let job=jobs.iter_mut().find(|job|job.id==id).and_then(|job|if claim(job,&run_id,now,manual){Some(job.clone())}else{None});
    Ok(Plan{jobs,job})
}
#[cfg(test)]mod tests{
    use super::*;
    use chrono::Timelike;
    #[test]fn one_claim_per_slot_and_recovery(){
        let now=Local.with_ymd_and_hms(2026,1,7,12,0,0).single().unwrap();let ms=now.timestamp_millis() as u64;
        let mut job=Job{id:"j".into(),source_id:"a".into(),url:"https://github.com/a/b".into(),enabled:true,weekday:now.weekday().num_days_from_sunday(),hour:now.hour(),minute:now.minute(),missed:"skip".into(),install:false,created_at:ms-86_400_000,last_slot:None,last_slot_day:None,last_run:None};
        assert!(claim(&mut job,"r",ms,false));assert!(!claim(&mut job,"r2",ms,false));
        recover(std::slice::from_mut(&mut job));assert_eq!(job.last_run.as_ref().unwrap().outcome,"interrupted");assert!(!claim(&mut job,"r3",ms,false));
    }
    #[test]fn manual_claim_respects_creation_time_and_previous_run_identity(){
        let mut job=jobs(&serde_json::json!([{"id":"j","sourceId":"a","url":"https://github.com/a/b","enabled":true,"weekday":1,"hour":23,"minute":0,"missed":"skip","install":false,"createdAt":1000}])).unwrap().pop().unwrap();
        assert!(!claim(&mut job,"r",999,true));
        assert!(claim(&mut job,"r",2000,true));
        recover(std::slice::from_mut(&mut job));
        assert!(!claim(&mut job,"r",3000,true));
        assert!(!claim(&mut job,"other",1999,true));
        assert!(claim(&mut job,"other",3000,true));
    }
    #[test]fn deadline_selection_is_stable_and_prefers_expiring_slots(){
        let now=Local.with_ymd_and_hms(2026,1,7,12,0,0).single().unwrap();
        let ms=now.timestamp_millis() as u64;
        let short=Job{id:"short".into(),source_id:"s".into(),url:"https://github.com/a/b".into(),enabled:true,weekday:now.weekday().num_days_from_sunday(),hour:now.hour(),minute:now.minute(),missed:"skip".into(),install:false,created_at:ms-86_400_000,last_slot:None,last_slot_day:None,last_run:None};
        let long=Job{id:"long".into(),source_id:"l".into(),missed:"within-day".into(),..short.clone()};
        let tie=Job{id:"aaa".into(),source_id:"a".into(),..short.clone()};
        assert_eq!(next_due_index(&[long.clone(),short.clone()],ms),Some(1));
        assert_eq!(next_due_index(&[short.clone(),long.clone()],ms),Some(0));
        assert_eq!(next_due_index(&[short.clone(),tie,long.clone()],ms),Some(1));
        assert_eq!(next_due_index(&[long,short],ms+300_000),Some(0));
    }
    #[test]fn a_later_epoch_for_the_same_local_day_is_not_a_new_slot(){
        let mut job=jobs(&serde_json::json!([{"id":"j","sourceId":"a","url":"https://github.com/a/b","enabled":true,"weekday":1,"hour":23,"minute":0,"missed":"skip","install":false,"createdAt":1,"lastSlot":1000,"lastSlotDay":"2026-12-07"}])).unwrap().pop().unwrap();
        assert!(already_claimed(&job,2000,"2026-12-07"));
        assert!(!already_claimed(&job,2000,"2026-12-14"));
        assert!(already_claimed(&job,500,"2026-12-14"));
        job.last_slot_day=None;assert!(!already_claimed(&job,2000,"2026-12-07"));
        assert!(!valid_day("2026-02-30",1));assert!(!valid_day("2026-12-08",1));
    }
    #[test]fn rejects_duplicate_jobs_and_malformed_journal(){
        let row=serde_json::json!({"id":"j","sourceId":"a","url":"https://github.com/a/b","enabled":true,"weekday":1,"hour":23,"minute":0,"missed":"skip","install":false,"createdAt":1});
        assert!(jobs(&serde_json::json!([row,row])).is_err());
        let mut row=row;row["sourceId"]=serde_json::json!("app.example");assert!(jobs(&serde_json::json!([row])).is_ok());
        for invalid in [serde_json::json!(0),Value::Null]{let mut bad=row.clone();bad["lastSlot"]=invalid;assert!(jobs(&serde_json::json!([bad])).is_err());}
        row["id"]=serde_json::json!("constructor");assert!(jobs(&serde_json::json!([row])).is_err());
    }
}
