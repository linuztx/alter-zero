//! The ssh connection the terminal is at the other end of: whether there is
//! one, and whether it has been given all it can carry
//! (`docs/architecture/scrollback-refill.md` *The pace*).
//!
//! A terminal on this machine holds the writer up for as long as it is
//! behind. Over ssh what is written goes to the server and its socket, which
//! take in about a megabyte before anybody is held up, and a key's echo waits
//! behind all of it. The kernel knows how much that is: on Linux every
//! connection has a row in `/proc/net/tcp`.

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::net::{IpAddr, SocketAddr};
#[cfg(target_os = "linux")]
use std::path::Path;

#[cfg(target_os = "linux")]
use crate::pty::probe::{stat_line, stat_parent};

/// How much of the kernel's table is read, some four hundred connections'
/// worth. A slice waits for it, so on a server busier than that the
/// connection counts as one the kernel says nothing about.
const MOST_READ: u64 = 64 * 1024;

/// About how many bytes one segment carries. The kernel counts what may be on
/// the line at once in those.
const SEGMENT: u64 = 1448;

/// How much longer than at its quickest an acknowledgement may take, in
/// hundredths of a second, before the line counts as full.
const LATE: u64 = 10;

/// What a line may have on its way however late the last of it was.
const A_LITTLE: u64 = 16 * 1024;

/// Whether the terminal is at the other end of an ssh connection, by what
/// `var` says the login set: `SSH_CONNECTION`, `SSH_CLIENT` or `SSH_TTY`. One
/// that is set but empty names none.
#[must_use]
pub fn over_ssh(var: impl Fn(&str) -> Option<OsString>) -> bool {
    ["SSH_CONNECTION", "SSH_CLIENT", "SSH_TTY"]
        .into_iter()
        .any(|name| var(name).is_some_and(|value| !value.is_empty()))
}

/// Whether an ssh server started this process. The shell that a `sudo -i` or
/// a `su -` opens over ssh has none of the variables [`over_ssh`] goes by.
#[must_use]
pub fn under_sshd() -> bool {
    #[cfg(target_os = "linux")]
    return descends_from_sshd(std::process::id(), |pid| {
        stat_line(Path::new(&format!("/proc/{pid}/stat"))).ok()
    });
    #[cfg(not(target_os = "linux"))]
    false
}

/// Whether one of the processes that `pid` comes from is an ssh server's, by
/// the `/proc/PID/stat` line `stat` has of each.
#[cfg(target_os = "linux")]
fn descends_from_sshd(mut pid: u32, stat: impl Fn(u32) -> Option<String>) -> bool {
    // As deep as a chain of shells gets, and no further.
    for _ in 0..64 {
        let Some(line) = stat(pid) else {
            return false;
        };
        let name = line
            .split_once('(')
            .and_then(|(_, rest)| rest.rsplit_once(')'));
        if name.is_some_and(|(name, _)| name.starts_with("sshd") || name == "dropbear") {
            return true;
        }
        let Some(parent) = stat_parent(&line) else {
            return false;
        };
        pid = parent;
    }
    false
}

/// The connection an ssh session runs over, as the server's kernel lists it.
pub struct SshLine {
    /// The tables its row may be in, and what tells the row there: both ends,
    /// and that they are connected.
    rows: Vec<(&'static str, String)>,
    /// The shortest [`Row::timeout`] so far: with nothing in the way.
    quickest: u64,
}

/// What the kernel's row says of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Row {
    /// How many bytes it was given that the other end has not acknowledged.
    waiting: u64,
    /// How many TCP lets on their way at once.
    allowed: u64,
    /// How long TCP waits for an acknowledgement before it sends again, in
    /// hundredths of a second: what one takes as a rule, and some more.
    timeout: u64,
}

impl SshLine {
    /// The one that `SSH_CONNECTION` names: the client's address and port,
    /// then the server's. `None` for a client on this machine, which is the
    /// end of some tunnel, the line itself behind it.
    #[must_use]
    pub fn named(connection: &str) -> Option<Self> {
        let mut fields = connection.split(' ');
        let mut end = || -> Option<SocketAddr> {
            let ip = fields.next()?.parse().ok()?;
            Some(SocketAddr::new(ip, fields.next()?.parse().ok()?))
        };
        let (there, here) = (end()?, end()?);
        (!there.ip().to_canonical().is_loopback()).then(|| Self::between(here, there))
    }

    fn between(here: SocketAddr, there: SocketAddr) -> Self {
        let mapped = |end: SocketAddr| match end.ip() {
            IpAddr::V4(ip) => SocketAddr::new(ip.to_ipv6_mapped().into(), end.port()),
            IpAddr::V6(_) => end,
        };
        // A server that listens on IPv6 for both has its IPv4 clients there.
        let mut rows = vec![("/proc/net/tcp6", row(mapped(here), mapped(there)))];
        if here.is_ipv4() {
            rows.insert(0, ("/proc/net/tcp", row(here, there)));
        }
        Self {
            rows,
            quickest: u64::MAX,
        }
    }

    /// Whether it has been given all it can carry, so that whatever is
    /// written now waits: on this machine, behind what TCP won't let go yet,
    /// or on the way, in some router's queue. `None` where the kernel doesn't
    /// say.
    #[must_use]
    pub fn is_full(&mut self) -> Option<bool> {
        self.is_full_within(MOST_READ)
    }

    fn is_full_within(&mut self, most: u64) -> Option<bool> {
        let row = self.rows.iter().find_map(|(table, row)| {
            let mut text = String::new();
            let read = File::open(table).ok()?.take(most).read_to_string(&mut text);
            read.ok().and_then(|_| row_in(&text, row))
        });
        row.map(|row| self.is_full_by(row))
    }

    fn is_full_by(&mut self, row: Row) -> bool {
        self.quickest = self.quickest.min(row.timeout);
        let late = row.timeout - self.quickest > LATE;
        row.waiting > row.allowed || (late && row.waiting > A_LITTLE)
    }
}

/// What a row of the kernel's tables says of a connection from `here` to
/// `there`: each address as it stands in memory, a number for every four
/// bytes, and `01` for connected.
fn row(here: SocketAddr, there: SocketAddr) -> String {
    let end = |end: SocketAddr| {
        let octets = match end.ip() {
            IpAddr::V4(ip) => ip.octets().to_vec(),
            IpAddr::V6(ip) => ip.octets().to_vec(),
        };
        let words = octets
            .chunks_exact(4)
            .map(|word| u32::from_ne_bytes([word[0], word[1], word[2], word[3]]));
        let ip: String = words.map(|word| format!("{word:08X}")).collect();
        format!("{ip}:{:04X}", end.port())
    };
    format!(" {} {} 01 ", end(here), end(there))
}

/// The row in `table` that holds `ends`.
fn row_in(table: &str, ends: &str) -> Option<Row> {
    let at = table.find(ends)? + ends.len();
    let (row, _) = table[at..].split_once('\n')?;
    let mut fields = row.split_ascii_whitespace();
    let (waiting, _) = fields.next()?.split_once(':')?;
    let timeout = fields.nth(7)?.parse().ok()?;
    let segments: u64 = fields.nth(2)?.parse().ok()?;
    Some(Row {
        waiting: u64::from_str_radix(waiting, 16).ok()?,
        allowed: segments * SEGMENT,
        timeout,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `/proc/net/tcp` on a server that listens and has one ssh session, at
    /// rest: 176 bytes to be acknowledged, ten segments allowed.
    const AT_REST: &str = "  \
  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 0100630A:0016 00000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 3117 1 00000000cb2e7d25 100 0 0 10 0
   1: 0100630A:0016 0200630A:8CAE 01 000000B0:00000000 01:0000000C 00000000     0        0 3563859 4 000000005c9522c6 26 4 17 10 -1
";

    /// Its row a moment after 400 KB were written: 119 KB to be
    /// acknowledged, forty segments allowed.
    const BEHIND: &str = "   \
   1: 0100630A:0016 0200630A:8CAE 01 0001D14C:00000000 01:0000000A 00000000     0        0 3563859 3 000000005c9522c6 26 4 17 40 -1
";

    /// What that session's `SSH_CONNECTION` says.
    const CONNECTION: &str = "10.99.0.2 36014 10.99.0.1 22";

    /// That connection, and what it makes of its row in `table`.
    fn line() -> SshLine {
        SshLine::named(CONNECTION).expect("a connection")
    }
    fn is_full(line: &mut SshLine, table: &str) -> Option<bool> {
        let row = line.rows[0].1.clone();
        row_in(table, &row).map(|row| line.is_full_by(row))
    }

    #[test]
    fn a_line_is_full_once_it_has_more_than_may_be_on_it() {
        let line = &mut line();
        assert_eq!(is_full(line, AT_REST), Some(false));
        assert_eq!(is_full(line, BEHIND), Some(true));
        // Forty segments are 58 KB, and up to that it is merely in use.
        let in_use = BEHIND.replace("0001D14C", "0000E000");
        assert_eq!(is_full(line, &in_use), Some(false));
    }

    #[test]
    fn a_line_is_full_once_what_goes_down_it_takes_longer() {
        // A router on the way that queues a second's worth: nothing is lost,
        // so TCP lets ever more on its way, and all of it waits there.
        let deep = |waiting: &str, timeout: &str| {
            BEHIND
                .replace("0001D14C", waiting)
                .replace(" 26 4 17 40 ", &format!(" {timeout} 4 17 400 "))
        };
        let line = &mut line();
        // Acknowledged as soon as ever, and still a tenth of a second later.
        assert_eq!(is_full(line, &deep("0001D14C", "26")), Some(false));
        assert_eq!(is_full(line, &deep("0001D14C", "36")), Some(false));
        assert_eq!(is_full(line, &deep("0001D14C", "37")), Some(true));
        // What is late by now is what was sent before. With little left on
        // its way the next slice is what shows the line is free again.
        assert_eq!(is_full(line, &deep("00004000", "37")), Some(false));
        assert_eq!(is_full(line, &deep("00004001", "37")), Some(true));
        // Seen first behind a whole conversation, it is as slow as that has
        // made it, and gets quicker.
        let line = &mut SshLine::named(CONNECTION).expect("a connection");
        assert_eq!(is_full(line, &deep("0001D14C", "90")), Some(false));
        assert_eq!(is_full(line, &deep("0001D14C", "45")), Some(false));
        assert_eq!(is_full(line, &deep("0001D14C", "56")), Some(true));
    }

    #[test]
    fn a_connection_the_table_does_not_have_says_nothing() {
        // A tmux that was attached over another connection since, or an end
        // that is not this kernel's.
        let row = &rows("10.99.0.2 36015 10.99.0.1 22")[0].1;
        assert_eq!(row_in(AT_REST, row), None);
        // One that is closing keeps its row, in another state.
        let row = &rows(CONNECTION)[0].1;
        let closing = AT_REST.replace(" 01 000000B0", " 06 000000B0");
        assert_eq!(row_in(&closing, row), None);
        // The table is read up to a size, which can fall inside the row.
        for cut in 0..AT_REST.len() {
            assert_eq!(row_in(&AT_REST[..cut], row), None, "cut at {cut}");
        }
    }

    fn rows(connection: &str) -> Vec<(&'static str, String)> {
        SshLine::named(connection).expect("a connection").rows
    }

    #[test]
    fn an_address_is_looked_for_as_the_kernel_writes_it() {
        assert_eq!(
            rows(CONNECTION),
            [
                (
                    "/proc/net/tcp",
                    " 0100630A:0016 0200630A:8CAE 01 ".to_string()
                ),
                // A server listening on IPv6 for both takes it there.
                (
                    "/proc/net/tcp6",
                    " 0000000000000000FFFF00000100630A:0016 \
                     0000000000000000FFFF00000200630A:8CAE 01 "
                        .to_string()
                ),
            ]
        );
        assert_eq!(
            rows("2001:db8::7 52144 2001:db8::1 22"),
            [(
                "/proc/net/tcp6",
                " B80D0120000000000000000001000000:0016 \
                 B80D0120000000000000000007000000:CBB0 01 "
                    .to_string()
            )]
        );
    }

    #[test]
    fn what_names_no_line_of_its_own_is_none() {
        for connection in [
            "",
            "10.99.0.2 36014",
            "10.99.0.2 36014 10.99.0.1",
            "laptop 36014 10.99.0.1 22",
            "10.99.0.2 99999 10.99.0.1 22",
            // The near end of a tunnel.
            "127.0.0.1 36014 127.0.0.1 22",
            "::1 36014 ::1 22",
        ] {
            assert!(SshLine::named(connection).is_none(), "{connection:?}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_shell_behind_sudo_is_still_under_the_ssh_server() {
        // Each was started by the one after it.
        let is_under = |chain: &str| {
            let names: Vec<&str> = chain.split(" < ").collect();
            descends_from_sshd(1000, |pid| {
                let name = names.get(pid.checked_sub(1000)? as usize)?;
                let parent = pid + 1;
                Some(format!("{pid} ({name}) S {parent} {pid} {pid} 34816 0"))
            })
        };
        assert!(is_under(
            "az < bash < sudo < sudo < bash < sshd < sshd < systemd"
        ));
        // Its name since OpenSSH 9.8, and a container it is the first in.
        assert!(is_under(
            "az < fish < su < zsh < sshd-session < sshd < init"
        ));
        assert!(is_under("az < sh < sshd"));
        // The one small servers have.
        assert!(is_under("az < ash < su < ash < dropbear < dropbear < init"));
        assert!(!is_under("az < bash < kitty < systemd"));
        // A name can hold anything.
        assert!(!is_under("az < a) S 1 (sshd < systemd"));
        // One that can't be read, or that goes round, ends the walk.
        assert!(!descends_from_sshd(7, |_| None));
        assert!(!descends_from_sshd(7, |_| Some("7 (bash) S 7 7".into())));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_connection_nobody_reads_is_full_until_somebody_does() {
        use std::io::Write;
        use std::net::{TcpListener, TcpStream};
        use std::time::{Duration, Instant};

        let listener = TcpListener::bind("127.0.0.1:0").expect("a listener");
        let address = listener.local_addr().expect("its address");
        let mut there = TcpStream::connect(address).expect("connect");
        let (mut here, _) = listener.accept().expect("accept");
        let mut line = SshLine::between(address, there.local_addr().expect("its address"));
        // The tests around this one leave rows of their own behind.
        let mut is_full = || line.is_full_within(u64::MAX);
        assert_eq!(is_full(), Some(false));

        here.set_nonblocking(true).expect("nonblocking");
        while here.write(&[0; 64 * 1024]).is_ok() {}
        assert_eq!(is_full(), Some(true));

        there.set_nonblocking(true).expect("nonblocking");
        let started = Instant::now();
        while is_full() == Some(true) {
            assert!(started.elapsed() < Duration::from_secs(10), "still full");
            while there.read(&mut [0; 64 * 1024]).is_ok() {}
        }
        assert_eq!(is_full(), Some(false));
    }
}
