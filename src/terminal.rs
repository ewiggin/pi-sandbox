//! Interactive terminal relay. The sandbox gets its own controlling terminal;
//! only bytes and window dimensions cross the PTY boundary.
use crate::Result;
use std::{
    collections::VecDeque,
    io, mem,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::{CommandExt, ExitStatusExt},
    },
    process::{Child, Command, Stdio},
};

fn check(value: libc::c_int) -> io::Result<libc::c_int> {
    if value < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(value)
    }
}

pub fn interactive() -> bool {
    unsafe { libc::isatty(0) == 1 && libc::isatty(1) == 1 }
}

struct TerminalState {
    termios: libc::termios,
    flags: Vec<(i32, i32)>,
    mask: libc::sigset_t,
}
impl Drop for TerminalState {
    fn drop(&mut self) {
        unsafe {
            libc::tcsetattr(0, libc::TCSANOW, &self.termios);
            for &(fd, flags) in &self.flags {
                libc::fcntl(fd, libc::F_SETFL, flags);
            }
            libc::sigprocmask(libc::SIG_SETMASK, &self.mask, std::ptr::null_mut());
        }
    }
}
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        // On relay failure, never leave an orphaned sandbox behind.
        if matches!(self.0.try_wait(), Ok(None)) {
            unsafe {
                libc::kill(-(self.0.id() as i32), libc::SIGKILL);
            }
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

fn resize(master: i32) -> io::Result<()> {
    let mut size: libc::winsize = unsafe { mem::zeroed() };
    unsafe {
        check(libc::ioctl(0, libc::TIOCGWINSZ, &mut size))?;
        check(libc::ioctl(master, libc::TIOCSWINSZ, &size))?;
    }
    Ok(())
}

// Read/write only after poll, with nonblocking descriptors and bounded queues.
fn receive(fd: i32, queue: &mut VecDeque<u8>) -> io::Result<bool> {
    let mut buf = [0u8; 8192];
    let n = unsafe { libc::read(fd, buf.as_mut_ptr().cast(), buf.len()) };
    if n > 0 {
        queue.extend(&buf[..n as usize]);
        return Ok(true);
    }
    if n == 0 {
        return Ok(false);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EIO) => Ok(false), // Linux PTY slave closed
        Some(libc::EAGAIN | libc::EINTR) => Ok(true),
        _ => Err(error),
    }
}
fn send(fd: i32, queue: &mut VecDeque<u8>) -> io::Result<()> {
    let bytes = queue.as_slices().0;
    let n = unsafe { libc::write(fd, bytes.as_ptr().cast(), bytes.len()) };
    if n >= 0 {
        queue.drain(..n as usize);
        return Ok(());
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::EAGAIN | libc::EINTR) => Ok(()),
        _ => Err(error),
    }
}

pub fn run(command: &mut Command) -> Result<i32> {
    // SAFETY: all FFI pointers refer to initialized or writable local storage;
    // owned descriptors are closed by RAII. pre_exec uses only async-signal-safe
    // syscalls, without allocation or locking.
    unsafe {
        let mut termios = mem::zeroed();
        check(libc::tcgetattr(0, &mut termios))?;
        let mut signals = mem::zeroed();
        libc::sigemptyset(&mut signals);
        for signal in [
            libc::SIGWINCH,
            libc::SIGTERM,
            libc::SIGINT,
            libc::SIGHUP,
            libc::SIGQUIT,
        ] {
            libc::sigaddset(&mut signals, signal);
        }
        let mut mask = mem::zeroed();
        check(libc::sigprocmask(libc::SIG_BLOCK, &signals, &mut mask))?;
        let mut state = TerminalState {
            termios,
            flags: Vec::new(),
            mask,
        };
        let signal_fd = OwnedFd::from_raw_fd(check(libc::signalfd(
            -1,
            &signals,
            libc::SFD_CLOEXEC | libc::SFD_NONBLOCK,
        ))?);
        let (mut master, mut slave) = (-1, -1);
        check(libc::openpty(
            &mut master,
            &mut slave,
            std::ptr::null_mut(),
            &termios,
            std::ptr::null(),
        ))?;
        let master = OwnedFd::from_raw_fd(master);
        let slave = OwnedFd::from_raw_fd(slave);
        check(libc::fcntl(
            master.as_raw_fd(),
            libc::F_SETFD,
            libc::FD_CLOEXEC,
        ))?;
        check(libc::fcntl(
            slave.as_raw_fd(),
            libc::F_SETFD,
            libc::FD_CLOEXEC,
        ))?;
        resize(master.as_raw_fd())?;
        command
            .stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave.try_clone()?))
            .stderr(Stdio::from(slave.try_clone()?));
        command.pre_exec(move || {
            check(libc::sigprocmask(
                libc::SIG_SETMASK,
                &mask,
                std::ptr::null_mut(),
            ))?;
            check(libc::setsid())?;
            check(libc::ioctl(0, libc::TIOCSCTTY, 0))?;
            Ok(())
        });
        let mut child = Process(command.spawn()?);
        // Command owns its configured Stdio descriptors: release those too.
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        drop(slave);
        for fd in [0, 1, master.as_raw_fd()] {
            state
                .flags
                .push((fd, check(libc::fcntl(fd, libc::F_GETFL))?));
        }
        for &(fd, flags) in &state.flags {
            check(libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK))?;
        }
        let mut raw = termios;
        libc::cfmakeraw(&mut raw);
        check(libc::tcsetattr(0, libc::TCSANOW, &raw))?;
        let (mut input, mut output) = (VecDeque::new(), VecDeque::new());
        let (mut stdin_open, mut pty_open) = (true, true);
        let mut status = None;
        loop {
            if status.is_none() {
                status = child.0.try_wait()?;
            }
            if status.is_some() && !pty_open && output.is_empty() {
                break;
            }
            let mut fds = [
                libc::pollfd {
                    fd: if stdin_open && pty_open && input.len() < 65536 {
                        0
                    } else {
                        -1
                    },
                    events: libc::POLLIN,
                    revents: 0,
                },
                libc::pollfd {
                    fd: if pty_open { master.as_raw_fd() } else { -1 },
                    events: (if output.len() < 65536 {
                        libc::POLLIN
                    } else {
                        0
                    }) | (if !input.is_empty() { libc::POLLOUT } else { 0 }),
                    revents: 0,
                },
                libc::pollfd {
                    fd: if output.is_empty() { -1 } else { 1 },
                    events: libc::POLLOUT,
                    revents: 0,
                },
                libc::pollfd {
                    fd: signal_fd.as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                },
            ];
            if libc::poll(fds.as_mut_ptr(), fds.len() as _, 100) < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(io::Error::last_os_error().into());
            }
            if fds[3].revents & libc::POLLIN != 0 {
                let mut info: libc::signalfd_siginfo = mem::zeroed();
                while libc::read(
                    signal_fd.as_raw_fd(),
                    (&mut info as *mut libc::signalfd_siginfo).cast(),
                    mem::size_of_val(&info),
                ) > 0
                {
                    if info.ssi_signo as i32 == libc::SIGWINCH {
                        resize(master.as_raw_fd())?;
                    } else {
                        libc::kill(-(child.0.id() as i32), info.ssi_signo as i32);
                    }
                }
            }
            if fds[0].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0 {
                stdin_open = receive(0, &mut input)?;
                if !stdin_open {
                    libc::kill(-(child.0.id() as i32), libc::SIGHUP);
                }
            }
            if fds[1].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0
                && output.len() < 65536
            {
                pty_open = receive(master.as_raw_fd(), &mut output)?;
            }
            if pty_open && fds[1].revents & libc::POLLOUT != 0 {
                if let Err(error) = send(master.as_raw_fd(), &mut input) {
                    if error.raw_os_error() == Some(libc::EIO) {
                        // The slave can close between poll and write. Keep
                        // draining output and preserve the child's exit code.
                        input.clear();
                    } else {
                        return Err(error.into());
                    }
                }
            }
            if fds[2].revents & libc::POLLOUT != 0 {
                send(1, &mut output)?;
            }
            if fds[2].revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 {
                return Err(
                    io::Error::new(io::ErrorKind::BrokenPipe, "terminal output closed").into(),
                );
            }
        }
        let status = status.unwrap();
        Ok(status
            .code()
            .unwrap_or_else(|| 128 + status.signal().unwrap_or(1)))
    }
}
