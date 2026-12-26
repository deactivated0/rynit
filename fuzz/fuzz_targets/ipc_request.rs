#![no_main]

use libfuzzer_sys::fuzz_target;
use rynit::ipc::{MAX_REQUEST, decode_request};

fuzz_target!(|data: &[u8]| {
    let decoded = decode_request(data);
    if data.len() > MAX_REQUEST || data.is_empty() {
        assert!(decoded.is_err() || (data.is_empty() && decoded.unwrap().is_none()));
        return;
    }
    if let Ok(Some((command, argument))) = decoded {
        assert!(!command.is_empty());
        assert!(
            command
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte == b'-')
        );
        assert!(!argument.chars().any(char::is_control));
        assert!(data.starts_with(b"R1\n"));
    }
});
