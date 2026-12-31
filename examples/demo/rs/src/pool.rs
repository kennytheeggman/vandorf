//! The native types of ../../sys/pool.sys and their funcs. Each keeps what
//! its clones share in an `Arc`.

use crate::app::types::{List, Next, Str};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone)]
pub struct Jobs {
    // None once it's closed.
    sender: Arc<Mutex<Option<SyncSender<i64>>>>,
    receiver: Arc<Mutex<Receiver<i64>>>,
}

pub fn open_jobs(room: i64) -> Result<Jobs, String> {
    let (sender, receiver) = sync_channel(room as usize);
    Ok(Jobs { sender: Arc::new(Mutex::new(Some(sender))), receiver: Arc::new(Mutex::new(receiver)) })
}

pub fn add(jobs: &Jobs, job: i64) -> Result<(), String> {
    // Cloned out, so the lock isn't held while waiting for room.
    let sender = jobs.sender.lock().unwrap().clone();
    sender.ok_or("the queue is closed")?.send(job).map_err(|e| e.to_string())
}

pub fn close(jobs: &Jobs) -> Result<(), String> {
    *jobs.sender.lock().unwrap() = None;
    Ok(())
}

pub fn take(jobs: &Jobs) -> Result<Next, String> {
    Ok(jobs.receiver.lock().unwrap().recv().map_or(Next::Empty, Next::Job))
}

/// Stands in for real work: takes 50 ms.
pub fn do_job(_job: i64) -> Result<(), String> {
    std::thread::sleep(Duration::from_millis(50));
    Ok(())
}

#[derive(Default)]
struct Counts {
    now: i64,
    most: i64,
}

#[derive(Clone)]
pub struct Gauge(Arc<Mutex<Counts>>);

pub fn new_gauge() -> Result<Gauge, String> {
    Ok(Gauge(Arc::default()))
}

pub fn start(gauge: &Gauge) -> Result<(), String> {
    let mut c = gauge.0.lock().unwrap();
    c.now += 1;
    c.most = c.most.max(c.now);
    Ok(())
}

pub fn stop(gauge: &Gauge) -> Result<(), String> {
    gauge.0.lock().unwrap().now -= 1;
    Ok(())
}

pub fn most(gauge: &Gauge) -> Result<i64, String> {
    Ok(gauge.0.lock().unwrap().most)
}

pub fn report(done: List<i64>, most: i64) -> Result<Str, String> {
    let each: Vec<String> = done.iter().map(i64::to_string).collect();
    Ok(format!("{} jobs: {}, at most {most} at once", done.iter().sum::<i64>(), each.join(" + ")).into())
}
