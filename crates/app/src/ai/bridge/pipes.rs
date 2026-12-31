//! Some workspace sandboxes allow private FIFOs but deny Unix socket connects.
//! The shared FIFO carries only atomic 16-byte call IDs. Each call has its own
//! request and reply pipes, so concurrent clients never read each other's data.
use super::{Answer, LIMIT, Query, Reply, dispatch};
use rustix::fs::{AtFlags, Mode, OFlags, openat, unlinkat};
use std::{
    fs::File,
    io::{self, Read, Write},
    os::unix::fs::FileTypeExt,
    path::Path,
    sync::{Arc, mpsc},
    thread,
    time::{Duration, Instant},
};

const INBOX: &str = "calls.fifo";
type Id = [u8; 16];
const TIMEOUT: Duration = Duration::from_secs(15);

fn create(path: &Path, name: &str) -> io::Result<()> {
    use nix::sys::stat::Mode as Permissions;
    Ok(nix::unistd::mkfifo(
        &path.join(name),
        Permissions::S_IRUSR | Permissions::S_IWUSR,
    )?)
}

// Resolve only generated basenames relative to the original turn directory.
// Never follow a link or transfer bytes to a regular file.
fn pipe(dir: &File, name: &str, access: OFlags) -> io::Result<File> {
    let flags = access | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let file = File::from(openat(dir, name, flags, Mode::empty())?);
    if !file.metadata()?.file_type().is_fifo() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

fn names(id: Id) -> [String; 2] {
    let token = u128::from_be_bytes(id);
    [format!("{token:032x}.in"), format!("{token:032x}.out")]
}

pub(super) struct Inbox {
    dir: Arc<File>,
    calls: File,
}

impl Inbox {
    pub(super) fn open(path: &Path) -> io::Result<Self> {
        let dir = File::open(path)?;
        create(path, INBOX)?;
        let calls = pipe(&dir, INBOX, OFlags::RDWR)?;
        Ok(Self {
            dir: Arc::new(dir),
            calls,
        })
    }

    pub(super) fn poll(&self, tx: &mpsc::SyncSender<(Query, Reply)>) {
        // Bound stalled clients and keep all payload I/O off the UI thread.
        if Arc::strong_count(&self.dir) > 4 {
            return;
        }
        let mut id = Id::default();
        if (&self.calls).read(&mut id).ok() != Some(id.len()) {
            return;
        }
        let dir = self.dir.clone();
        let tx = tx.clone();
        thread::spawn(move || -> io::Result<()> {
            let [input, output] = names(id);
            let mut reader = pipe(&dir, &input, OFlags::RDONLY)?;
            let mut writer = pipe(&dir, &output, OFlags::WRONLY)?;
            let bytes = receive(
                &mut reader,
                2 * LIMIT,
                Instant::now() + Duration::from_secs(5),
            )?;
            let answer = dispatch(&tx, &bytes);
            send(
                &mut writer,
                &serde_json::to_vec(&answer)?,
                Instant::now() + Duration::from_secs(5),
            )
        });
    }
}

pub(super) fn call(path: &Path, query: &Query) -> io::Result<Answer<String>> {
    let dir = File::open(path)?;
    let mut inbox = pipe(&dir, INBOX, OFlags::WRONLY)?;
    let mut id = Id::default();
    aws_lc_rs::rand::fill(&mut id).map_err(|_| io::Error::other("Call ID unavailable"))?;
    let [input, output] = names(id);
    create(path, &input)?;
    let result = (|| {
        create(path, &output)?;
        let result = exchange(&dir, &mut inbox, id, query);
        let _ = unlinkat(&dir, &output, AtFlags::empty());
        result
    })();
    let _ = unlinkat(&dir, &input, AtFlags::empty());
    result
}

fn exchange(dir: &File, inbox: &mut File, id: Id, query: &Query) -> io::Result<Answer<String>> {
    let [input, output] = names(id);
    // Hold both ends until the server opens its descriptors. No blocking open
    // and no EOF race if the client publishes before the next UI poll.
    let mut writer = pipe(dir, &input, OFlags::RDWR)?;
    let mut reader = pipe(dir, &output, OFlags::RDWR)?;
    let deadline = Instant::now() + TIMEOUT + query.decode_budget();
    inbox.write_all(&id)?;
    send(&mut writer, &serde_json::to_vec(query)?, deadline)?;
    let reply = receive(&mut reader, 16 * 1024 * 1024, deadline)?;
    Ok(serde_json::from_slice(&reply)?)
}

fn send(file: &mut File, bytes: &[u8], deadline: Instant) -> io::Result<()> {
    for chunk in [&(bytes.len() as u64).to_be_bytes()[..], bytes] {
        transfer(chunk.len(), deadline, |at| file.write(&chunk[at..]))?;
    }
    Ok(())
}

fn receive(file: &mut File, limit: u64, deadline: Instant) -> io::Result<Vec<u8>> {
    let mut header = [0; 8];
    transfer(header.len(), deadline, |at| file.read(&mut header[at..]))?;
    let len = u64::from_be_bytes(header);
    if len > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; len as usize];
    transfer(bytes.len(), deadline, |at| file.read(&mut bytes[at..]))?;
    Ok(bytes)
}

fn transfer(
    len: usize,
    deadline: Instant,
    mut step: impl FnMut(usize) -> io::Result<usize>,
) -> io::Result<()> {
    let mut at = 0;
    while at < len {
        if Instant::now() >= deadline {
            return Err(io::ErrorKind::TimedOut.into());
        }
        match step(at) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => at += n,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(3))
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::bridge::Bridge;

    #[test]
    fn parallel_requests_use_private_pipes_and_close_with_the_turn() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let path = dir.path().to_owned();
        let bridge = Bridge::open(dir, path.clone());
        let calls = ["tools", "list", "propose", "voices"];
        let clients = calls.map(|arg| {
            let folder = path.clone();
            thread::spawn(move || {
                let query = Query {
                    draft: None,
                    folder: folder.clone(),
                    args: vec![arg.into()],
                    body: "x".repeat(LIMIT as usize),
                };
                let reply = call(&folder, &query).unwrap();
                if arg == "propose" {
                    assert_eq!(reply.unwrap_err(), "approval required");
                } else {
                    assert_eq!(reply.unwrap(), arg.repeat(50_000));
                }
            })
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen = std::collections::HashSet::new();
        while seen.len() < calls.len() {
            assert!(Instant::now() < deadline);
            if let Some((query, reply)) = bridge.receive() {
                assert_eq!(query.folder, bridge.folder);
                assert_eq!(query.body.len(), LIMIT as usize);
                let arg = &query.args[0];
                assert!(seen.insert(arg.clone()));
                reply
                    .send(if arg == "propose" {
                        Err("approval required".into())
                    } else {
                        Ok(arg.repeat(50_000))
                    })
                    .unwrap();
            }
            thread::sleep(Duration::from_millis(2));
        }
        for client in clients {
            client.join().unwrap();
        }
        assert_eq!(path.read_dir().unwrap().count(), 2);
        drop(bridge);
        assert!(!path.exists());
    }

    #[test]
    fn reject_regular_files_links_and_oversized_frames() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = File::open(tmp.path()).unwrap();
        std::fs::write(tmp.path().join("regular"), "unchanged").unwrap();
        std::os::unix::fs::symlink("regular", tmp.path().join("link")).unwrap();
        for name in ["regular", "link"] {
            assert!(pipe(&dir, name, OFlags::WRONLY).is_err());
        }
        create(tmp.path(), INBOX).unwrap();
        let mut fifo = pipe(&dir, INBOX, OFlags::RDWR).unwrap();
        fifo.write_all(&u64::MAX.to_be_bytes()).unwrap();
        assert_eq!(
            receive(&mut fifo, LIMIT, Instant::now() + TIMEOUT)
                .unwrap_err()
                .kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            receive(&mut fifo, LIMIT, Instant::now())
                .unwrap_err()
                .kind(),
            io::ErrorKind::TimedOut
        );
    }
}
