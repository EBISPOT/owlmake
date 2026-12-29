//! Where what a fetch brings is held until the whole of it is there.
//!
//! A fetch that fails leaves no file, and a program that reads from one is given
//! nothing of it, so what comes is held back until it has all come. A document may be
//! larger than the memory there is: more than a little of one is held on disk.

use std::io::{Read, Seek as _, Write};

/// What a fetch puts the bytes it gets in.
pub(crate) trait Store: Write {
    /// How many bytes are in it.
    fn held(&self) -> u64;

    /// Keep the first `to` of them and let the rest go.
    fn cut(&mut self, to: u64) -> std::io::Result<()>;
}

impl Store for Vec<u8> {
    fn held(&self) -> u64 {
        self.len() as u64
    }

    fn cut(&mut self, to: u64) -> std::io::Result<()> {
        self.truncate(usize::try_from(to).unwrap_or(usize::MAX));
        Ok(())
    }
}

/// A [`Store`] that holds up to [`Spool::IN_MEMORY`] bytes in memory, and more in a file.
/// The file loses its name as soon as it is made, so it is gone when this process is,
/// whatever ends that.
pub(crate) struct Spool {
    folder: std::path::PathBuf,
    memory: Vec<u8>,
    file: Option<std::fs::File>,
    held: u64,
}

impl Spool {
    const IN_MEMORY: usize = 1 << 20;

    /// One whose file is in `folder`, or among the temporary files of the machine where
    /// `folder` takes none.
    pub(crate) fn new(folder: &std::path::Path) -> Spool {
        Spool { folder: folder.to_path_buf(), memory: Vec::new(), file: None, held: 0 }
    }

    fn file_without_a_name(&self) -> std::io::Result<std::fs::File> {
        static MADE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!(".om-fetch-{}-{number}", std::process::id());
        let made_in = |folder: &std::path::Path| {
            let path = folder.join(&name);
            let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).open(&path)?;
            std::fs::remove_file(&path)?;
            Ok(file)
        };
        made_in(&self.folder).or_else(|why| made_in(&std::env::temp_dir()).map_err(|_| why))
    }

    /// All that is in it, from the first byte on.
    pub(crate) fn read(&mut self) -> std::io::Result<Box<dyn Read + '_>> {
        match &mut self.file {
            Some(file) => {
                file.rewind()?;
                Ok(Box::new(file))
            }
            None => Ok(Box::new(self.memory.as_slice())),
        }
    }

    /// Write all that is in it to `out`.
    pub(crate) fn copy_to<W: Write + ?Sized>(&mut self, out: &mut W) -> std::io::Result<()> {
        match &mut self.file {
            Some(file) => {
                file.rewind()?;
                std::io::copy(file, out).map(drop)
            }
            None => out.write_all(&self.memory),
        }
    }
}

impl Write for Spool {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.write_all(bytes).map(|()| bytes.len())
    }

    fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        if self.file.is_none() && self.memory.len() + bytes.len() > Self::IN_MEMORY {
            let mut file = self.file_without_a_name()?;
            file.write_all(&self.memory)?;
            self.memory = Vec::new();
            self.file = Some(file);
        }
        match &mut self.file {
            Some(file) => {
                file.seek(std::io::SeekFrom::Start(self.held))?;
                file.write_all(bytes)?;
            }
            None => self.memory.extend_from_slice(bytes),
        }
        self.held += bytes.len() as u64;
        Ok(())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Store for Spool {
    fn held(&self) -> u64 {
        self.held
    }

    fn cut(&mut self, to: u64) -> std::io::Result<()> {
        if to < self.held {
            match &mut self.file {
                Some(file) => file.set_len(to)?,
                None => self.memory.cut(to)?,
            }
            self.held = to;
        }
        Ok(())
    }
}

/// Why [`pour`] stopped before the end.
#[derive(Debug)]
pub(crate) enum Stopped {
    Reading(std::io::Error),
    Writing(std::io::Error),
}

/// Put what `from` gives into `into`, all but the first `but` bytes, and say how many
/// bytes that and those are.
pub(crate) fn pour(mut from: impl Read, but: u64, into: &mut dyn Store) -> Result<u64, Stopped> {
    let mut some = vec![0; 1 << 16];
    let mut given: u64 = 0;
    loop {
        let n = match from.read(&mut some) {
            Ok(0) => return Ok(given),
            Ok(n) => n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Stopped::Reading(e)),
        };
        let passed_over = usize::try_from(but.saturating_sub(given)).map_or(n, |left| left.min(n));
        into.write_all(&some[passed_over..n]).map_err(Stopped::Writing)?;
        given += n as u64;
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// What is put in a spool comes out of it whole, held in memory or on disk, cut or
    /// added to after it was read, and a folder that takes no file is not needed for one.
    #[test]
    fn a_spool_gives_back_what_it_was_given() {
        let missing = std::path::Path::new("no/such/folder");
        for folder in [std::env::temp_dir().as_path(), missing] {
            let (mut spool, mut told) = (Spool::new(folder), Vec::new());
            let many: Vec<u8> = (0..Spool::IN_MEMORY / 2 + 10).map(|i| (i % 251) as u8).collect();
            for (round, cut) in [None, Some(7), None, Some(1_000_000), None, None, Some(3)].into_iter().enumerate() {
                for store in [&mut spool as &mut dyn Store, &mut told] {
                    if let Some(cut) = cut {
                        store.cut(cut).unwrap();
                    }
                    assert_eq!(pour(&many[..], round as u64, store).unwrap(), many.len() as u64);
                }
                let (mut copied, mut read) = (Vec::new(), Vec::new());
                spool.copy_to(&mut copied).unwrap();
                spool.read().unwrap().read_to_end(&mut read).unwrap();
                assert!(copied == told && read == told && spool.held() == told.held(), "round {round} in {}", folder.display());
            }
            assert!(spool.file.is_some());
        }
    }
}
