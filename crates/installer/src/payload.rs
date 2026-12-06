//! The files carried inside the installer.

use crate::plan::Payload;

/// Why the embedded payload cannot be installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PayloadError {
    /// The installer was built before the myTerm binary existed.
    MissingBinary,
    /// The embedded bytes do not look like an executable.
    NotExecutable,
}

impl std::fmt::Display for PayloadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PayloadError::MissingBinary => write!(
                f,
                "this installer was built without the myTerm binary. Build it first with \
                 `cargo build --release -p myterm`, then rebuild the installer \
                 (or set MYTERM_BIN to the binary's path)"
            ),
            PayloadError::NotExecutable => {
                write!(f, "the embedded myTerm binary is not a valid executable")
            }
        }
    }
}

impl std::error::Error for PayloadError {}

/// Check that `bytes` start like an ELF, PE or Mach-O executable.
pub fn validate_binary(bytes: &[u8]) -> Result<(), PayloadError> {
    if bytes.is_empty() {
        return Err(PayloadError::MissingBinary);
    }
    const MAGICS: [&[u8]; 7] = [
        b"\x7fELF",
        b"MZ",
        // Mach-O, both byte orders, 32 and 64 bit.
        b"\xfe\xed\xfa\xce",
        b"\xfe\xed\xfa\xcf",
        b"\xce\xfa\xed\xfe",
        b"\xcf\xfa\xed\xfe",
        // Universal ("fat") Mach-O.
        b"\xca\xfe\xba\xbe",
    ];
    if MAGICS.iter().any(|magic| bytes.starts_with(magic)) {
        Ok(())
    } else {
        Err(PayloadError::NotExecutable)
    }
}

/// The myTerm binary, copied (or left empty) by `build.rs`.
const BINARY: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/myterm.bin"));

/// What was embedded at build time.
pub fn embedded() -> Result<Payload, PayloadError> {
    assemble(BINARY.to_vec())
}

macro_rules! icon {
    ($($size:literal),*) => {
        vec![$(($size, include_bytes!(concat!("../../../assets/icon/png/", $size, ".png")).to_vec())),*]
    };
}

/// Build the payload from a myTerm binary plus the icons embedded at compile time.
pub fn assemble(binary: Vec<u8>) -> Result<Payload, PayloadError> {
    validate_binary(&binary)?;
    Ok(Payload {
        version: env!("CARGO_PKG_VERSION").to_string(),
        binary,
        desktop: include_str!("../../../packaging/linux/myterm.desktop").to_string(),
        svg: include_bytes!("../../../assets/icon/myterm.svg").to_vec(),
        png: icon!(16, 24, 32, 48, 64, 128, 256, 512),
        icns: include_bytes!("../../../assets/icon/myterm.icns").to_vec(),
        ico: include_bytes!("../../../assets/icon/myterm.ico").to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ELF: &[u8] = b"\x7fELF\x02\x01\x01\x00rest";
    const PE: &[u8] = b"MZ\x90\x00rest";
    const MACHO_64_LE: &[u8] = b"\xcf\xfa\xed\xferest";
    const MACHO_FAT: &[u8] = b"\xca\xfe\xba\xberest";

    #[test]
    fn empty_binary_means_it_was_not_embedded() {
        assert_eq!(validate_binary(b""), Err(PayloadError::MissingBinary));
    }

    #[test]
    fn text_or_garbage_is_not_an_executable() {
        assert_eq!(
            validate_binary(b"#!/bin/sh\necho hi\n"),
            Err(PayloadError::NotExecutable)
        );
        assert_eq!(
            validate_binary(b"PK\x03\x04zip"),
            Err(PayloadError::NotExecutable)
        );
        assert_eq!(validate_binary(b"\x7f"), Err(PayloadError::NotExecutable));
    }

    #[test]
    fn elf_pe_and_macho_are_accepted() {
        for bytes in [ELF, PE, MACHO_64_LE, MACHO_FAT] {
            assert_eq!(validate_binary(bytes), Ok(()), "{bytes:?}");
        }
    }

    #[test]
    fn the_error_tells_the_user_how_to_fix_it() {
        let message = PayloadError::MissingBinary.to_string();
        assert!(
            message.contains("cargo build --release -p myterm"),
            "{message}"
        );
        assert!(message.contains("MYTERM_BIN"), "{message}");
    }

    #[test]
    fn assemble_rejects_a_bad_binary() {
        assert_eq!(
            assemble(Vec::new()).unwrap_err(),
            PayloadError::MissingBinary
        );
        assert_eq!(
            assemble(b"nope".to_vec()).unwrap_err(),
            PayloadError::NotExecutable
        );
    }

    #[test]
    fn assemble_carries_the_binary_version_and_every_icon() {
        let payload = assemble(ELF.to_vec()).unwrap();
        assert_eq!(payload.binary, ELF);
        assert_eq!(payload.version, env!("CARGO_PKG_VERSION"));

        let sizes: Vec<u32> = payload.png.iter().map(|(s, _)| *s).collect();
        assert_eq!(sizes, vec![16, 24, 32, 48, 64, 128, 256, 512]);
        for (size, bytes) in &payload.png {
            assert!(
                bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
                "{size}px is not a PNG"
            );
        }
        assert!(String::from_utf8_lossy(&payload.svg).contains("<svg"));
        assert!(payload.icns.starts_with(b"icns"));
        assert!(payload.ico.starts_with(&[0, 0, 1, 0]), "ICO header");
    }

    #[test]
    fn the_desktop_entry_matches_the_app_id_and_icon_name() {
        let payload = assemble(ELF.to_vec()).unwrap();
        for line in ["Exec=myterm", "Icon=myterm", "StartupWMClass=myterm"] {
            assert!(payload.desktop.lines().any(|l| l == line), "missing {line}");
        }
    }
}
