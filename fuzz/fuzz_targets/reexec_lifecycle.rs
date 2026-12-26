#![no_main]

use libfuzzer_sys::fuzz_target;
use rynit::reexec::LifecycleSnapshot;

fuzz_target!(|data: &[u8]| {
    if let Ok(snapshot) = LifecycleSnapshot::decode(data) {
        let encoded = snapshot
            .encode()
            .expect("decoded lifecycle snapshots must remain encodable");
        let decoded = LifecycleSnapshot::decode(&encoded)
            .expect("encoded lifecycle snapshots must remain decodable");
        assert_eq!(decoded, snapshot);
    }
});
