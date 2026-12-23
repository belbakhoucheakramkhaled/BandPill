use bandpill::ipc::{try_acquire_named_mutex, IpcCommand};
use std::sync::mpsc::channel;

#[test]
fn test_ipc_command_variants() {
    let (tx, rx) = channel::<IpcCommand>();

    tx.send(IpcCommand::Wake).expect("send Wake");
    tx.send(IpcCommand::ShowTab("datasaver".to_string()))
        .expect("send ShowTab");
    tx.send(IpcCommand::TestAlert).expect("send TestAlert");
    tx.send(IpcCommand::Reset).expect("send Reset");

    assert!(matches!(rx.recv().unwrap(), IpcCommand::Wake));
    if let IpcCommand::ShowTab(tab) = rx.recv().unwrap() {
        assert_eq!(tab, "datasaver");
    } else {
        panic!("expected ShowTab");
    }
    assert!(matches!(rx.recv().unwrap(), IpcCommand::TestAlert));
    assert!(matches!(rx.recv().unwrap(), IpcCommand::Reset));
}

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
