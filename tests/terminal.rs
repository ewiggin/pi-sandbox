//! PTY tests require no namespaces, Pi installation or network.
#[path = "../src/terminal.rs"]
mod terminal;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
use std::{
    io, mem,
    os::fd::{AsRawFd, FromRawFd, OwnedFd},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn relay_helper() {
    if std::env::var_os("PI_TEST_TERMINAL_HELPER").is_none() {
        return;
    }
    assert!(terminal::interactive());
    let mut before = unsafe { mem::zeroed::<libc::termios>() };
    unsafe {
        assert_eq!(libc::tcgetattr(0, &mut before), 0);
    }
    let flags = unsafe { libc::fcntl(0, libc::F_GETFL) };
    let mode = std::env::var("PI_TEST_TERMINAL_HELPER").unwrap();
    let mut command = Command::new("/bin/sh");
    if mode == "failure" {
        command = Command::new("/does-not-exist");
        assert!(terminal::run(&mut command).is_err());
    } else {
        command.args(["-c", "trap 'stty size < /dev/tty' WINCH; stty size < /dev/tty; echo READY; while :; do read -r line || continue; test \"$line\" = quit && exit 37; done"]);
        let code = terminal::run(&mut command).unwrap();
        assert_eq!(code, if mode == "signal" { 143 } else { 37 });
    }
    let mut after = unsafe { mem::zeroed::<libc::termios>() };
    unsafe {
        assert_eq!(libc::tcgetattr(0, &mut after), 0);
    }
    assert_eq!(before.c_lflag, after.c_lflag);
    assert_eq!(before.c_iflag, after.c_iflag);
    assert_eq!(before.c_oflag, after.c_oflag);
    assert_eq!(before.c_cc, after.c_cc);
    assert_eq!(flags, unsafe { libc::fcntl(0, libc::F_GETFL) });
    println!("RESTORED");
}

fn await_text(fd: i32, text: &str) {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut output = String::new();
    while Instant::now() < deadline {
        let mut poll = libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        if unsafe { libc::poll(&mut poll, 1, 100) } <= 0 {
            continue;
        }
        let mut bytes = [0; 8192];
        let n = unsafe { libc::read(fd, bytes.as_mut_ptr().cast(), bytes.len()) };
        if n <= 0 {
            break;
        }
        output.push_str(&String::from_utf8_lossy(&bytes[..n as usize]));
        if output.contains(text) {
            return;
        }
    }
    panic!("expected {text:?}, got {output:?}");
}

fn exercise(mode: &str) {
    unsafe {
        let (mut master, mut slave) = (-1, -1);
        let size = libc::winsize {
            ws_row: 24,
            ws_col: 80,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        assert_eq!(
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null(),
                &size
            ),
            0
        );
        let master = OwnedFd::from_raw_fd(master);
        let slave = OwnedFd::from_raw_fd(slave);
        libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(slave.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
        let mut child = Command::new(std::env::current_exe().unwrap())
            .env("PI_TEST_TERMINAL_HELPER", mode)
            .stdin(Stdio::from(slave.try_clone().unwrap()))
            .stdout(Stdio::from(slave.try_clone().unwrap()))
            .stderr(Stdio::from(slave.try_clone().unwrap()))
            .spawn()
            .unwrap();
        // Kill/reap even if an assertion fails, avoiding hung test processes.
        struct Guard<'a>(&'a mut std::process::Child);
        impl Drop for Guard<'_> {
            fn drop(&mut self) {
                let _ = self.0.kill();
                let _ = self.0.wait();
            }
        }
        let guard = Guard(&mut child);
        if mode != "failure" {
            await_text(master.as_raw_fd(), "READY");
            if mode == "signal" {
                assert_eq!(libc::kill(guard.0.id() as i32, libc::SIGTERM), 0);
            } else {
                let size = libc::winsize {
                    ws_row: 41,
                    ws_col: 132,
                    ..size
                };
                assert_eq!(libc::ioctl(slave.as_raw_fd(), libc::TIOCSWINSZ, &size), 0);
                assert_eq!(libc::kill(guard.0.id() as i32, libc::SIGWINCH), 0);
                // dash may defer a trap until its blocking read completes.
                assert_eq!(libc::write(master.as_raw_fd(), b"\n".as_ptr().cast(), 1), 1);
                await_text(master.as_raw_fd(), "41 132");
                assert_eq!(
                    libc::write(master.as_raw_fd(), b"quit\n".as_ptr().cast(), 5),
                    5
                );
            }
        }
        await_text(master.as_raw_fd(), "RESTORED");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(status) = guard.0.try_wait().unwrap() {
                assert!(status.success());
                break;
            }
            assert!(
                Instant::now() < deadline,
                "relay did not exit: {}",
                io::Error::last_os_error()
            );
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

// Use a single-threaded executable: like the actual launcher, the relay must
// block signals before any threads exist so signalfd receives them reliably.
fn main() {
    if std::env::var_os("PI_TEST_TERMINAL_HELPER").is_some() {
        relay_helper();
    } else {
        for mode in ["normal", "signal", "failure"] {
            exercise(mode);
            println!("PTY {mode}: ok");
        }
    }
}
