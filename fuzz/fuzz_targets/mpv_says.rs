#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| viddy_player::fuzzing::mpv_says(data));
