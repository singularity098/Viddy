#![no_main]
libfuzzer_sys::fuzz_target!(|data: &[u8]| viddy_core::fuzzing::ffmpeg_says(data));
