//! What Linux itself keeps from the process of an extension. The interpreter gives an extension nothing but five functions;
//! this is for the day the interpreter is wrong. What the window had open and the process was started with, as the files of a
//! graphics driver, is of no use to it either.
use seccompiler::{
    BackendError, BpfProgram, Error, SeccompAction, SeccompCmpArgLen::Dword, SeccompCmpOp,
    SeccompCondition, SeccompFilter, SeccompRule, apply_filter,
};

/// Calls that only have to do with the memory, the signals and the end of whoever makes them.
const OF_ITS_OWN: [i64; 12] = [
    libc::SYS_brk,
    libc::SYS_exit,
    libc::SYS_exit_group,
    libc::SYS_futex,
    libc::SYS_getrandom,
    libc::SYS_madvise,
    libc::SYS_mremap,
    libc::SYS_munmap,
    libc::SYS_rt_sigaction,
    libc::SYS_rt_sigprocmask,
    libc::SYS_rt_sigreturn,
    libc::SYS_sigaltstack,
];

/// From here on this thread reads its standard input, writes its standard output and error, and has memory, which is of no
/// file and never run. Whatever else it wants of the system is refused. It cannot be undone.
///
/// # Errors
/// When this system does not do it. Nothing may be run then.
pub fn shut_in() -> Result<(), Error> {
    let rule = |conditions: &[(u8, SeccompCmpOp, i32)]| {
        let conditions = conditions.iter().map(|(argument, compare, value)| {
            SeccompCondition::new(
                *argument,
                Dword,
                compare.clone(),
                u64::from(value.cast_unsigned()),
            )
        });
        SeccompRule::new(conditions.collect::<Result<_, _>>()?)
    };
    let only = |file| rule(&[(0, SeccompCmpOp::Eq, file)]);
    let has = |flag: i32| SeccompCmpOp::MaskedEq(u64::from(flag.cast_unsigned()));
    let never_run = (2, has(libc::PROT_EXEC), 0);
    let of_no_file = (3, has(libc::MAP_ANONYMOUS), libc::MAP_ANONYMOUS);

    let mut calls: Vec<(i64, Vec<SeccompRule>)> =
        OF_ITS_OWN.iter().map(|&call| (call, Vec::new())).collect();
    calls.extend([
        (libc::SYS_read, vec![only(libc::STDIN_FILENO)?]),
        (
            libc::SYS_write,
            vec![only(libc::STDOUT_FILENO)?, only(libc::STDERR_FILENO)?],
        ),
        (
            libc::SYS_mmap,
            vec![rule(&[never_run.clone(), of_no_file])?],
        ),
        (libc::SYS_mprotect, vec![rule(&[never_run])?]),
    ]);
    let refused = SeccompAction::Errno(libc::EPERM.cast_unsigned());
    let filter = SeccompFilter::new(
        calls.into_iter().collect(),
        refused,
        SeccompAction::Allow,
        std::env::consts::ARCH.try_into()?,
    )?;
    let filter: BpfProgram = filter
        .try_into()
        .map_err(|error: BackendError| Error::from(error))?;
    apply_filter(&filter)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustix::process::{getpid, test_kill_process};
    use std::{
        fs::File,
        io::{Read, Write},
        net::{TcpStream, UdpSocket},
        process::Command,
    };

    #[test]
    fn who_is_shut_in_has_memory_and_nothing_else() {
        let mut held = File::open("/proc/self/status").unwrap();
        let mut null = File::options().write(true).open("/dev/null").unwrap();
        let itself = getpid();
        // It holds for the thread that asks for it.
        let tried = std::thread::spawn(move || {
            assert!(held.read(&mut [0; 8]).is_ok() && null.write(&[0]).is_ok());
            test_kill_process(itself).unwrap();
            shut_in().unwrap();
            let refused = [
                ("open", File::open("/proc/self/status").is_err()),
                ("read what it was given", held.read(&mut [0; 8]).is_err()),
                ("write to it", null.write(&[0]).is_err()),
                ("listen", UdpSocket::bind("127.0.0.1:0").is_err()),
                ("connect", TcpStream::connect("127.0.0.1:9").is_err()),
                ("start another", Command::new("true").status().is_err()),
                ("signal", test_kill_process(itself).is_err()),
            ];
            let room = vec![1u8; 64 << 20];
            let sum = room.iter().map(|&one| u64::from(one)).sum::<u64>();
            // Whoever drops these closes them, which it may not either.
            (refused, sum, held, null)
        });
        let (refused, sum, ..) = tried.join().unwrap();
        for (what, refused) in refused {
            assert!(refused, "it can {what}");
        }
        assert_eq!(sum, 64 << 20);
    }
}
