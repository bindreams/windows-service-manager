//! Tests for `JobObject`. These actually create kernel objects and spawn
//! processes — but no SCM access needed, so they run without admin.

use std::process::Command;
use std::time::Duration;

use super::JobObject;

#[skuld::test]
fn create_and_drop_does_not_leak() {
    // Create + drop several jobs; the only signal we have that something
    // went wrong is a panic / non-OK Result inside `create_kill_on_close`.
    for _ in 0..16 {
        let _ = JobObject::create_kill_on_close().expect("CreateJobObjectW");
    }
}

#[skuld::test]
fn assigning_a_running_child_then_dropping_kills_it() {
    let job = JobObject::create_kill_on_close().unwrap();

    // A long-lived child that will outlive the test if nothing kills it.
    // `cmd /c timeout /t 30` is universally available on Windows.
    let mut child = Command::new("cmd")
        .args(["/c", "timeout", "/t", "30", "/nobreak"])
        .spawn()
        .expect("spawn timeout helper");

    job.assign(&child).expect("assign to job");
    drop(job);

    // After the job is closed, the child should die. Wait at most 5
    // seconds; if it's still running at that point, the assign or drop
    // failed silently.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(Some(_)) = child.try_wait() {
            // Reap explicitly so we don't leak a zombie handle.
            let _ = child.wait();
            return;
        }
        if std::time::Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let _ = child.kill();
    let _ = child.wait();
    panic!("child did not die within 5s after Job Object dropped");
}
