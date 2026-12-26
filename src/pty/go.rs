//! Was a program built by Go? The probe asks when a program's first thread
//! reads the terminal beside threads at work (`pty::probe::weigh_reads`,
//! `docs/tools/interactive-shell.md`).
//!
//! In most languages `main` runs on the first thread, so a read there is the
//! program itself waiting. Go runs its goroutines on whatever thread is free,
//! the first one included: docker's CLI, which passes keys on to a container
//! for as long as it runs, does its reading there about half the time.
//!
//! Go's linker always leaves the runtime's function table in a section named
//! for it, `.gopclntab` (`.data.rel.ro.gopclntab` in a position-independent
//! program), and stripping keeps it, since the runtime reads it itself. So
//! the answer is in the file's section names: three short reads.

use std::path::Path;

/// What the name of the section holding Go's function table ends in.
const FUNCTION_TABLE: &[u8] = b"gopclntab";

/// The most of a file's section names that is read: a program has a few
/// dozen, in about a kilobyte.
const NAMES_MAX: usize = 64 * 1024;

/// Is the program at `path` one Go built? `false` for one that cannot be
/// read, or that is no ELF file with its section names left in.
#[must_use]
pub fn built_by_go(path: &Path) -> bool {
    use std::os::unix::fs::FileExt;
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    names_go(|offset, len| {
        let mut bytes = vec![0; len];
        file.read_exact_at(&mut bytes, offset).ok()?;
        Some(bytes)
    })
}

/// [`built_by_go`] of a file read through `read`: the bytes at an offset, as
/// many as asked for, or `None`.
fn names_go(read: impl Fn(u64, usize) -> Option<Vec<u8>>) -> bool {
    section_names(read).is_some_and(|names| {
        names
            .split(|&byte| byte == 0)
            .any(|name| name.ends_with(FUNCTION_TABLE))
    })
}

/// The section names of a 64-bit little-endian ELF file — what a program is
/// on every machine the probe knows the system calls of — one after another,
/// each ended by a NUL: the header says where the section table is and which
/// entry of it holds the names.
fn section_names(read: impl Fn(u64, usize) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let header = read(0, 0x40)?;
    if !header.starts_with(b"\x7fELF\x02\x01") {
        return None;
    }
    let short = |at: usize| -> Option<u64> {
        let bytes = header.get(at..at + 2)?.try_into().ok()?;
        Some(u16::from_le_bytes(bytes).into())
    };
    let table = long(&header, 0x28)?;
    if table == 0 {
        return None;
    }
    let (size, index) = (short(0x3a)?, short(0x3e)?);
    let names = read(table.checked_add(size * index)?, 0x28)?;
    let (at, len) = (long(&names, 0x18)?, long(&names, 0x20)?);
    read(at, usize::try_from(len).ok()?.min(NAMES_MAX))
}

/// The eight bytes at `at`, as the number they are.
fn long(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(at..at + 8)?.try_into().ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 64-bit little-endian ELF file of nothing but section names: its
    /// header, the names, then a table of an empty section and theirs.
    fn elf(names: &[&str]) -> Vec<u8> {
        let mut strings = vec![0u8];
        for name in names {
            strings.extend(name.as_bytes());
            strings.push(0);
        }
        let table = 64 + strings.len();
        let mut file = vec![0u8; 64];
        file[..6].copy_from_slice(b"\x7fELF\x02\x01");
        file[0x28..0x30].copy_from_slice(&(table as u64).to_le_bytes());
        file[0x3a..0x3c].copy_from_slice(&64u16.to_le_bytes());
        file[0x3c..0x3e].copy_from_slice(&2u16.to_le_bytes());
        file[0x3e..0x40].copy_from_slice(&1u16.to_le_bytes());
        file.extend(&strings);
        file.extend([0u8; 64]);
        let mut section = [0u8; 64];
        section[0x18..0x20].copy_from_slice(&64u64.to_le_bytes());
        section[0x20..0x28].copy_from_slice(&(strings.len() as u64).to_le_bytes());
        file.extend(section);
        file
    }

    fn go(file: &[u8]) -> bool {
        names_go(|offset, len| {
            let start = usize::try_from(offset).ok()?;
            Some(file.get(start..start.checked_add(len)?)?.to_vec())
        })
    }

    #[test]
    fn go_leaves_its_function_table_in_a_section_of_its_own() {
        assert!(go(&elf(&[".text", ".gopclntab", ".shstrtab"])));
        assert!(
            go(&elf(&[".text", ".data.rel.ro.gopclntab", ".shstrtab"])),
            "a position-independent program"
        );
        assert!(!go(&elf(&[".text", ".rodata", ".shstrtab"])), "C");
        assert!(!go(&elf(&[])));
    }

    #[test]
    fn a_file_that_is_no_such_elf_is_not_gos() {
        let program = elf(&[".gopclntab"]);
        assert!(!go(b""), "empty");
        assert!(!go(b"#!/bin/sh\n# .gopclntab\n"), "a script");
        assert!(!go(&program[..60]), "cut inside its header");
        assert!(!go(&program[..program.len() - 32]), "cut inside its table");
        let mut narrow = program.clone();
        narrow[4] = 1;
        assert!(!go(&narrow), "32-bit, whose header is laid out another way");
        let mut stripped = program.clone();
        stripped[0x28..0x30].fill(0);
        assert!(!go(&stripped), "no section table left (a packed program)");
        let mut wild = program;
        wild[0x28..0x30].fill(0xff);
        assert!(!go(&wild), "a table past the end of any file");
    }

    #[test]
    fn this_program_is_not_gos() {
        let own = std::env::current_exe().expect("a path to itself");
        assert!(!built_by_go(&own));
        assert!(!built_by_go(Path::new("/no/such/file")));
    }
}
