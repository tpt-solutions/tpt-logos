//! Capability coverage proofs.
//!
//! `#[prove_archon]` never looks at the function body: it proves that the named
//! capability covers the rights the function declares. The default policy is
//! `READ`, `WRITE`, `READ_WRITE`, `EXEC`, `ADMIN`, extended by `logos.caps` and
//! `LOGOS_CAPS`. Unknown capabilities are denied, never assumed.
//!
//! Run with `cargo run -p tpt-logos --example capabilities`.

use tpt_logos::prelude::*;

#[prove_archon(cap = "READ", requires = "READ", target = "header")]
pub fn read_header(header: &[u8]) -> u8 {
    header[0]
}

#[prove_archon(cap = "READ_WRITE", requires = "READ,WRITE", target = "buffer")]
pub fn write_byte(buffer: &mut [u8], value: u8) {
    buffer[0] = value;
}

#[prove_archon(cap = "ADMIN", requires = "READ,WRITE,EXEC", target = "kernel")]
pub fn reconfigure() {}

fn main() {
    let header = [7u8];
    assert_eq!(read_header(&header), 7);

    let mut buffer = [0u8; 1];
    write_byte(&mut buffer, 9);
    assert_eq!(buffer[0], 9);

    reconfigure();
    println!("all capability proofs hold");
}
