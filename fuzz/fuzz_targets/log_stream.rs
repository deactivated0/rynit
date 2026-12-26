#![no_main]

use libfuzzer_sys::fuzz_target;
use rynit::fuzz_log_ring;
use rynit::log_protocol::{Batch, Cursor, Entry};

fuzz_target!(|data: &[u8]| {
    fuzz_log_ring(data, data.first().is_some_and(|byte| byte & 1 != 0));

    let Ok(input) = std::str::from_utf8(data) else {
        return;
    };
    if let Ok(cursor) = Cursor::parse(input) {
        let encoded = cursor.request();
        let decoded = Cursor::parse(&encoded).expect("formatted cursor must parse");
        assert_eq!(decoded.epoch, cursor.epoch);
        assert_eq!(decoded.seq, cursor.seq);
    }
    let _ = Entry::parse(input);
    for requested in [
        Cursor::default(),
        Cursor { epoch: 1, seq: 1 },
        Cursor {
            epoch: u64::MAX,
            seq: u64::MAX,
        },
    ] {
        if let Ok(batch) = Batch::parse(input, requested) {
            let mut sequence = if batch.epoch == requested.epoch {
                requested.seq
            } else {
                0
            };
            sequence = sequence
                .checked_add(batch.lost)
                .expect("accepted lost count cannot overflow");
            for line in batch.records.lines() {
                sequence = sequence
                    .checked_add(1)
                    .expect("accepted record count cannot overflow");
                assert_eq!(Entry::parse(line).unwrap().seq, sequence);
            }
            assert!(sequence <= batch.available);
        }
    }
});
