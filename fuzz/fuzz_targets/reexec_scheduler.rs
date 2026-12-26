#![no_main]

use libfuzzer_sys::fuzz_target;
use rynit::reexec::SchedulerSnapshot;

fuzz_target!(|data: &[u8]| {
    if let Ok(snapshot) = SchedulerSnapshot::decode(data) {
        let encoded = snapshot
            .encode()
            .expect("decoded scheduler snapshots must remain encodable");
        let decoded = SchedulerSnapshot::decode(&encoded)
            .expect("encoded scheduler snapshots must remain decodable");
        assert_eq!(decoded, snapshot);
    }
});
