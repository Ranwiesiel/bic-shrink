use bic_ipc::instance::{AcquireError, InstanceGuard};
use std::time::{Duration, Instant};

#[test]
fn second_guard_is_refused_until_the_first_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bic.lock");
    let first = InstanceGuard::try_acquire_at(path.clone()).unwrap();
    assert!(first.is_some());
    assert!(InstanceGuard::try_acquire_at(path.clone())
        .unwrap()
        .is_none());
    drop(first);
    assert!(InstanceGuard::try_acquire_at(path).unwrap().is_some());
}

#[test]
fn acquire_at_times_out_when_held() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bic.lock");
    let _held = InstanceGuard::try_acquire_at(path.clone())
        .unwrap()
        .unwrap();
    let started = Instant::now();
    let err = InstanceGuard::acquire_at(path, Duration::from_millis(150)).unwrap_err();
    assert!(matches!(err, AcquireError::Busy));
    assert!(started.elapsed() >= Duration::from_millis(140));
}

#[test]
fn acquire_at_succeeds_when_free() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bic.lock");
    // Ruling: with nothing holding the lock, `acquire_at` succeeds.
    let guard = InstanceGuard::acquire_at(path.clone(), Duration::from_millis(150)).unwrap();
    // While that guard is alive, a second attempt on the same path is refused.
    assert!(InstanceGuard::try_acquire_at(path.clone())
        .unwrap()
        .is_none());
    drop(guard);
    assert!(InstanceGuard::try_acquire_at(path).unwrap().is_some());
}
