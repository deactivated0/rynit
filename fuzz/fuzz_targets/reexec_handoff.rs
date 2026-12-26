#![no_main]

use libfuzzer_sys::fuzz_target;
use rynit::reexec::HandoffSnapshot;

fuzz_target!(|data: &[u8]| {
    if let Ok(snapshot) = HandoffSnapshot::decode(data) {
        let encoded = snapshot
            .encode()
            .expect("decoded complete handoffs must remain encodable");
        let decoded = HandoffSnapshot::decode(&encoded)
            .expect("encoded complete handoffs must remain decodable");
        assert_eq!(decoded, snapshot);
    }
});
