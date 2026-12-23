use bandpill::ipc::try_acquire_named_mutex;

#[test]
fn test_single_instance_mutex_enforces_exclusivity() {
    let name = format!("Local\\BandPill_Test_Mutex_{}", std::process::id());
    let guard = try_acquire_named_mutex(&name).expect("first mutex acquire should succeed");
    assert!(
        try_acquire_named_mutex(&name).is_none(),
        "second mutex acquire while first is held must fail"
    );
    drop(guard);
    let guard2 = try_acquire_named_mutex(&name).expect("acquire after drop must succeed");
    drop(guard2);
}
