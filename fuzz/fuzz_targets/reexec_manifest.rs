#![no_main]

use libfuzzer_sys::fuzz_target;
use rynit::reexec::DescriptorManifest;

fuzz_target!(|data: &[u8]| {
    if let Ok(manifest) = DescriptorManifest::decode(data) {
        let encoded = manifest
            .encode()
            .expect("decoded manifests remain encodable");
        assert_eq!(encoded.as_slice(), data);
    }
});
