#![cfg(unix)]
//! Runs in its own process, because the lock can't be undone.

#[test]
fn nothing_gets_out() {
    berkelium_lock::engage().unwrap();
    for p in berkelium_lock::probe() {
        assert!(p.blocked, "{} got out: {}", p.name, p.detail);
    }
    // Local ports count too: another program there could pass things on.
    assert!(std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| std::net::TcpStream::connect(l.local_addr()?)).is_err());
}
