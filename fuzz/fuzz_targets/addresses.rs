#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| smb_shares::fuzzing::addresses(data));
